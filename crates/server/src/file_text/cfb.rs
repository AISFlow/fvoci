//! Pure-Rust bounded OLE2 Compound File Binary (MS-CFB) reader.
//!
//! Validates v3 (512-byte sectors) and v4 (4096-byte sectors) headers, walks DIFAT, FAT,
//! `MiniFAT`, and directory chains with cycle detection and strict sector/entry caps, and
//! extracts requested streams without panicking on malformed or adversarial inputs.

use std::collections::HashSet;

/// OLE2 Compound File magic header bytes.
pub(crate) const CFB_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Maximum sectors followed in metadata chains (FAT/DIFAT/MiniFAT/directory).
pub(crate) const MAX_CFB_META_SECTORS: usize = 4_096;
/// Maximum sectors followed in a single data-stream chain (65,536 × 512 B = 32 MiB).
pub(crate) const MAX_CFB_DATA_SECTORS: usize = 65_536;
/// Maximum directory entries parsed from a compound file.
pub(crate) const MAX_CFB_ENTRIES: usize = 4_096;

/// Size of the CFB file header in bytes.
const HEADER_SIZE: usize = 512;
/// Number of initial FAT sector pointers embedded in the CFB header.
const HEADER_DIFAT_COUNT: usize = 109;
/// Size of one CFB directory entry in bytes.
const ENTRY_SIZE: usize = 128;
/// Size of one mini-stream sector in bytes (`1 << 6`).
const MINI_SECTOR_SIZE: usize = 64;
/// Standard cutoff below which streams live inside the root mini-stream.
const MINI_STREAM_CUTOFF: u32 = 4_096;
/// Highest regular sector number per MS-CFB.
const MAX_REG_SECT: u32 = 0xFFFF_FFFA;
/// End-of-chain sentinel in FAT/MiniFAT/DIFAT tables.
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
/// Absent sibling/child sentinel in directory entries.
const NO_STREAM: u32 = 0xFFFF_FFFF;

const ENTRY_STORAGE: u8 = 1;
const ENTRY_STREAM: u8 = 2;
const ENTRY_ROOT: u8 = 5;

/// One parsed entry from a compound file's directory stream.
#[derive(Debug, Clone)]
pub(crate) struct DirectoryEntry {
    pub(crate) name: String,
    pub(crate) entry_type: u8,
    left: u32,
    right: u32,
    child: u32,
    start_sector: u32,
    size: u32,
}

/// Error reported by [`Cfb::read_stream_strict`] distinguishing budget exhaustion from
/// malformed/truncated compound file chains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CfbReadError {
    /// Stream entry, FAT/MiniFAT chain, or backing bytes are malformed or truncated.
    Corrupt,
    /// Declared stream size exceeds the remaining extraction budget or sector ceiling.
    BudgetExceeded,
}

/// Parsed structure of an OLE2 Compound File borrowed from its input byte slice.
#[derive(Debug)]
pub(crate) struct Cfb<'a> {
    bytes: &'a [u8],
    sector_size: usize,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    root_sectors: Vec<u32>,
    entries: Vec<DirectoryEntry>,
}

impl<'a> Cfb<'a> {
    /// Parses a compound file header, FAT, directory, and `MiniFAT` with strict bounds.
    /// Returns `None` if the bytes are truncated, cyclic, or not a valid v3/v4 CFB.
    pub(crate) fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < HEADER_SIZE || bytes.get(..8)? != CFB_SIGNATURE {
            return None;
        }
        let major = read_u16_le(bytes, 26)?;
        let byte_order = read_u16_le(bytes, 28)?;
        let sector_shift = read_u16_le(bytes, 30)?;
        let mini_shift = read_u16_le(bytes, 32)?;
        let mini_cutoff = read_u32_le(bytes, 56)?;
        if byte_order != 0xFFFE || mini_shift != 6 || mini_cutoff != MINI_STREAM_CUTOFF {
            return None;
        }
        let sector_size: usize = match (major, sector_shift) {
            (3, 9) => 512,
            (4, 12) => 4096,
            _ => return None,
        };
        let total_sectors = bytes.len().checked_sub(sector_size)? / sector_size;
        let fat_sectors = read_fat_sector_list(bytes, sector_size, total_sectors)?;
        let mut fat = read_u32_table(bytes, &fat_sectors, sector_size)?;
        fat.truncate(total_sectors);

        let first_dir = read_u32_le(bytes, 48)?;
        let dir_sectors = follow_chain(&fat, first_dir, MAX_CFB_META_SECTORS)?;
        let entries_per_sector = sector_size / ENTRY_SIZE;
        if dir_sectors.len().saturating_mul(entries_per_sector) > MAX_CFB_ENTRIES {
            return None;
        }
        let dir_bytes = gather_sectors(bytes, &dir_sectors, sector_size, usize::MAX)?;
        let entries = parse_directory(&dir_bytes, major)?;
        if entries.first()?.entry_type != ENTRY_ROOT {
            return None;
        }

        let first_mini_fat = read_u32_le(bytes, 60)?;
        let num_mini_fat = usize::try_from(read_u32_le(bytes, 64)?).ok()?;
        let mini_fat = if num_mini_fat == 0 {
            Vec::new()
        } else {
            if num_mini_fat > MAX_CFB_META_SECTORS {
                return None;
            }
            let mini_sectors = follow_chain(&fat, first_mini_fat, MAX_CFB_META_SECTORS)?;
            if mini_sectors.len() != num_mini_fat {
                return None;
            }
            read_u32_table(bytes, &mini_sectors, sector_size)?
        };
        let root_sectors = if mini_fat.is_empty() {
            Vec::new()
        } else {
            let root = entries.first()?;
            if root.size == 0 || root.start_sector == END_OF_CHAIN {
                Vec::new()
            } else {
                follow_chain(
                    &fat,
                    root.start_sector,
                    MAX_CFB_DATA_SECTORS.min(total_sectors),
                )?
            }
        };

        Some(Self {
            bytes,
            sector_size,
            fat,
            mini_fat,
            root_sectors,
            entries,
        })
    }

    /// Returns the directory entry at `idx`, if valid.
    pub(crate) fn entry(&self, idx: usize) -> Option<&DirectoryEntry> {
        self.entries.get(idx)
    }

    /// Walks all direct children of a storage entry (root is index `0`) with cycle detection.
    pub(crate) fn children_of(&self, storage_idx: usize) -> Vec<usize> {
        let Some(storage) = self.entries.get(storage_idx) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![storage.child];
        while let Some(id) = stack.pop() {
            if id == NO_STREAM {
                continue;
            }
            let Ok(idx) = usize::try_from(id) else {
                continue;
            };
            let Some(entry) = self.entries.get(idx) else {
                continue;
            };
            if seen.len() >= MAX_CFB_ENTRIES || !seen.insert(idx) {
                continue;
            }
            found.push(idx);
            stack.push(entry.left);
            stack.push(entry.right);
        }
        found
    }

    /// Finds a direct child stream of `storage_idx` by case-insensitive name.
    pub(crate) fn find_stream(&self, storage_idx: usize, name: &str) -> Option<usize> {
        self.children_of(storage_idx).into_iter().find(|&idx| {
            self.entries.get(idx).is_some_and(|entry| {
                entry.entry_type == ENTRY_STREAM && entry.name.eq_ignore_ascii_case(name)
            })
        })
    }

    /// Finds a direct child storage of `storage_idx` by case-insensitive name.
    pub(crate) fn find_storage(&self, storage_idx: usize, name: &str) -> Option<usize> {
        self.children_of(storage_idx).into_iter().find(|&idx| {
            self.entries.get(idx).is_some_and(|entry| {
                entry.entry_type == ENTRY_STORAGE && entry.name.eq_ignore_ascii_case(name)
            })
        })
    }

    /// Finds a top-level stream directly under Root Entry.
    pub(crate) fn root_stream(&self, name: &str) -> Option<usize> {
        self.find_stream(0, name)
    }

    /// Finds a top-level storage directly under Root Entry.
    pub(crate) fn root_storage(&self, name: &str) -> Option<usize> {
        self.find_storage(0, name)
    }

    /// Reads a stream's bytes up to `min(entry.size, *budget)`, deducting read bytes from
    /// `budget`. Returns `None` if the stream chain is invalid, cyclic, or truncated.
    pub(crate) fn read_stream(&self, entry_idx: usize, budget: &mut u64) -> Option<Vec<u8>> {
        let entry = self.entries.get(entry_idx)?;
        if entry.entry_type != ENTRY_STREAM {
            return None;
        }
        let want_u64 = u64::from(entry.size).min(*budget);
        let want = usize::try_from(want_u64).ok()?;
        if want == 0 {
            return Some(Vec::new());
        }
        let data = if entry.size < MINI_STREAM_CUTOFF {
            self.read_mini_stream(entry.start_sector, want)?
        } else {
            let sector_size_u64 = u64::try_from(self.sector_size).ok()?;
            let max_data_sectors = usize::try_from((*budget).div_ceil(sector_size_u64))
                .unwrap_or(MAX_CFB_DATA_SECTORS)
                .min(MAX_CFB_DATA_SECTORS);
            let needed_sectors = want.div_ceil(self.sector_size).min(max_data_sectors);
            let sectors = follow_chain_prefix(&self.fat, entry.start_sector, needed_sectors)?;
            if sectors.len().saturating_mul(self.sector_size) < want {
                return None;
            }
            gather_sectors(self.bytes, &sectors, self.sector_size, want)?
        };
        *budget = budget.saturating_sub(u64::try_from(data.len()).unwrap_or(0));
        Some(data)
    }

    /// Reads an entire stream strictly under `budget`, returning
    /// [`CfbReadError::BudgetExceeded`] if `entry.size` exceeds `*budget` or the sector cap
    /// and [`CfbReadError::Corrupt`] if the entry or chain is broken/truncated.
    pub(crate) fn read_stream_strict(
        &self,
        entry_idx: usize,
        budget: &mut u64,
    ) -> Result<Vec<u8>, CfbReadError> {
        let entry = self.entries.get(entry_idx).ok_or(CfbReadError::Corrupt)?;
        if entry.entry_type != ENTRY_STREAM {
            return Err(CfbReadError::Corrupt);
        }
        let size_u64 = u64::from(entry.size);
        if size_u64 > *budget {
            return Err(CfbReadError::BudgetExceeded);
        }
        let want = usize::try_from(size_u64).map_err(|_| CfbReadError::BudgetExceeded)?;
        if want == 0 {
            return Ok(Vec::new());
        }
        let data = if entry.size < MINI_STREAM_CUTOFF {
            self.read_mini_stream(entry.start_sector, want)
                .ok_or(CfbReadError::Corrupt)?
        } else {
            let needed_sectors = want.div_ceil(self.sector_size);
            if needed_sectors > MAX_CFB_DATA_SECTORS {
                return Err(CfbReadError::BudgetExceeded);
            }
            let sectors = follow_chain_prefix(&self.fat, entry.start_sector, needed_sectors)
                .ok_or(CfbReadError::Corrupt)?;
            if sectors.len().saturating_mul(self.sector_size) < want {
                return Err(CfbReadError::Corrupt);
            }
            gather_sectors(self.bytes, &sectors, self.sector_size, want)
                .ok_or(CfbReadError::Corrupt)?
        };
        *budget = budget.saturating_sub(u64::try_from(data.len()).unwrap_or(0));
        Ok(data)
    }

    fn read_mini_stream(&self, start_mini_sector: u32, want: usize) -> Option<Vec<u8>> {
        let root = self.entries.first()?;
        let mini_sectors = follow_chain(&self.mini_fat, start_mini_sector, MAX_CFB_META_SECTORS)?;
        if mini_sectors.len().saturating_mul(MINI_SECTOR_SIZE) < want {
            return None;
        }
        let root_size = usize::try_from(root.size).ok()?;
        let mut out = Vec::with_capacity(want);
        for &mini_sector in &mini_sectors {
            let remaining = want.saturating_sub(out.len());
            if remaining == 0 {
                break;
            }
            let mini_offset = usize::try_from(mini_sector)
                .ok()?
                .checked_mul(MINI_SECTOR_SIZE)?;
            let take = remaining.min(MINI_SECTOR_SIZE);
            if mini_offset.checked_add(take)? > root_size {
                return None;
            }
            let fat_idx = mini_offset / self.sector_size;
            let in_sector = mini_offset % self.sector_size;
            let file_sector = *self.root_sectors.get(fat_idx)?;
            let sector_start = sector_byte_offset(file_sector, self.sector_size)?;
            let slice_start = sector_start.checked_add(in_sector)?;
            let slice_end = slice_start.checked_add(take)?;
            out.extend_from_slice(self.bytes.get(slice_start..slice_end)?);
        }
        Some(out)
    }
}

/// Reads the list of FAT sector numbers from the header (up to 109) and the DIFAT chain.
fn read_fat_sector_list(
    bytes: &[u8],
    sector_size: usize,
    total_sectors: usize,
) -> Option<Vec<u32>> {
    let fat_count = usize::try_from(read_u32_le(bytes, 44)?).ok()?;
    if fat_count > MAX_CFB_META_SECTORS || fat_count > total_sectors {
        return None;
    }
    let mut fat_sectors = Vec::with_capacity(fat_count);
    for idx in 0..fat_count.min(HEADER_DIFAT_COUNT) {
        let sector = read_u32_le(bytes, 76 + idx * 4)?;
        if usize::try_from(sector).ok()? >= total_sectors {
            return None;
        }
        fat_sectors.push(sector);
    }
    let mut difat_next = read_u32_le(bytes, 68)?;
    let entries_per_difat = (sector_size / 4).checked_sub(1)?;
    let mut seen_difat = HashSet::new();
    while fat_sectors.len() < fat_count {
        if difat_next > MAX_REG_SECT
            || seen_difat.len() >= MAX_CFB_META_SECTORS
            || !seen_difat.insert(difat_next)
        {
            return None;
        }
        let base = sector_byte_offset(difat_next, sector_size)?;
        for idx in 0..entries_per_difat {
            if fat_sectors.len() >= fat_count {
                break;
            }
            let sector = read_u32_le(bytes, base.checked_add(idx * 4)?)?;
            if usize::try_from(sector).ok()? >= total_sectors {
                return None;
            }
            fat_sectors.push(sector);
        }
        difat_next = read_u32_le(bytes, base.checked_add(entries_per_difat * 4)?)?;
    }
    Some(fat_sectors)
}

/// Follows a sector chain in `table` starting at `start`, refusing cycles or chains
/// exceeding `max_sectors`.
fn follow_chain(table: &[u32], start: u32, max_sectors: usize) -> Option<Vec<u32>> {
    let mut sectors = Vec::new();
    let mut visited = HashSet::new();
    let mut current = start;
    while current != END_OF_CHAIN {
        if current > MAX_REG_SECT || sectors.len() >= max_sectors || !visited.insert(current) {
            return None;
        }
        let idx = usize::try_from(current).ok()?;
        let next = *table.get(idx)?;
        sectors.push(current);
        current = next;
    }
    Some(sectors)
}

/// Follows up to `needed_sectors` of a data-stream FAT chain, rejecting cycles and
/// invalid sector pointers while allowing budget-capped prefix reads.
fn follow_chain_prefix(table: &[u32], start: u32, needed_sectors: usize) -> Option<Vec<u32>> {
    let mut sectors = Vec::with_capacity(needed_sectors.min(4_096));
    let mut visited = HashSet::new();
    let mut current = start;
    while current != END_OF_CHAIN && sectors.len() < needed_sectors {
        if current > MAX_REG_SECT || !visited.insert(current) {
            return None;
        }
        let idx = usize::try_from(current).ok()?;
        let next = *table.get(idx)?;
        sectors.push(current);
        current = next;
    }
    Some(sectors)
}

/// Reads an array of little-endian `u32` values from `sectors`.
fn read_u32_table(bytes: &[u8], sectors: &[u32], sector_size: usize) -> Option<Vec<u32>> {
    let per_sector = sector_size / 4;
    let mut table = Vec::with_capacity(sectors.len().saturating_mul(per_sector));
    for &sector in sectors {
        let base = sector_byte_offset(sector, sector_size)?;
        let slice = bytes.get(base..base.checked_add(sector_size)?)?;
        for chunk in slice.as_chunks::<4>().0 {
            table.push(u32::from_le_bytes(*chunk));
        }
    }
    Some(table)
}

/// Concatenates bytes from `sectors` up to `limit` bytes.
fn gather_sectors(
    bytes: &[u8],
    sectors: &[u32],
    sector_size: usize,
    limit: usize,
) -> Option<Vec<u8>> {
    let total = sectors.len().saturating_mul(sector_size).min(limit);
    let mut out = Vec::with_capacity(total);
    for &sector in sectors {
        let remaining = total.saturating_sub(out.len());
        if remaining == 0 {
            break;
        }
        let base = sector_byte_offset(sector, sector_size)?;
        let take = remaining.min(sector_size);
        let slice = bytes.get(base..base.checked_add(take)?)?;
        out.extend_from_slice(slice);
    }
    Some(out)
}

/// Parses 128-byte directory entries from the directory stream.
fn parse_directory(directory: &[u8], major: u16) -> Option<Vec<DirectoryEntry>> {
    let count = directory.len() / ENTRY_SIZE;
    if count == 0 || count > MAX_CFB_ENTRIES {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for chunk in directory.as_chunks::<ENTRY_SIZE>().0 {
        let name_bytes = usize::from(read_u16_le(chunk, 64)?).min(64);
        let content_bytes = name_bytes.saturating_sub(2) & !1;
        let units: Vec<u16> = chunk
            .get(..content_bytes)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        let name = String::from_utf16_lossy(&units);
        let size_high = read_u32_le(chunk, 124)?;
        if major == 4 && size_high != 0 {
            return None;
        }
        entries.push(DirectoryEntry {
            name,
            entry_type: *chunk.get(66)?,
            left: read_u32_le(chunk, 68)?,
            right: read_u32_le(chunk, 72)?,
            child: read_u32_le(chunk, 76)?,
            start_sector: read_u32_le(chunk, 116)?,
            size: read_u32_le(chunk, 120)?,
        });
    }
    Some(entries)
}

fn sector_byte_offset(sector: u32, sector_size: usize) -> Option<usize> {
    usize::try_from(sector)
        .ok()?
        .checked_add(1)?
        .checked_mul(sector_size)
}

pub(crate) fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

pub(crate) fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
