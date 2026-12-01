//! The update of one committed transaction, read for [`super::ReadingCache::try_apply`]:
//! the blocks it adds, in the order the library takes them, and the ranges it deletes.

use std::collections::{HashMap, VecDeque};

use yrs::{ClientID, StateVector};

use super::ReadingCache;
use crate::reading::{Holds, clock, index};
use crate::scan::{self, Content, Id, Parent, Refusal};

pub(super) struct ParsedBlock<'bytes> {
    pub(super) client: u64,
    pub(super) begin: u32,
    pub(super) end: u32,
    pub(super) left: Option<Id>,
    pub(super) right: Option<Id>,
    pub(super) parent: Option<Parent<'bytes>>,
    pub(super) member: Option<&'bytes [u8]>,
    pub(super) holds: Holds,
    pub(super) utf8_len: usize,
    pub(super) has_non_bmp: bool,
    pub(super) wire_bytes: usize,
}

type ParsedTxn<'bytes> = (Vec<ParsedBlock<'bytes>>, Vec<(u64, u32, u32)>);

pub(super) fn parse_txn_update<'bytes>(
    txn_update: &'bytes [u8],
    before_sv: &StateVector,
) -> Result<Option<ParsedTxn<'bytes>>, Refusal> {
    let mut blocks = Vec::new();
    let mut deletes = Vec::new();
    let mut bad = false;
    let walked = scan::walk_detailed(
        txn_update,
        |(client, begin), change, wire_bytes| {
            let len = change.content.length();
            if len == 0 {
                return;
            }
            let end = begin.saturating_add(len);
            if scan::names_self(client, begin, end, change) {
                bad = true;
                return;
            }
            let (holds, utf8_len, has_non_bmp) = match change.content {
                Content::Collected(_) => (Holds::Collected, 0, false),
                Content::Deleted(_) => (Holds::Deleted, 0, false),
                Content::Letters(bytes) => (
                    Holds::Letters,
                    bytes.len(),
                    bytes.iter().any(|&b| b >= 0xf0),
                ),
                Content::Values(_) => (Holds::Values, 0, false),
                Content::Type => (Holds::Type, 0, false),
                Content::One => (Holds::One, 0, false),
            };
            blocks.push(ParsedBlock {
                client,
                begin: clock(begin),
                end: clock(end),
                left: change.left,
                right: change.right,
                parent: change.parent,
                member: change.member,
                holds,
                utf8_len,
                has_non_bmp,
                wire_bytes,
            });
        },
        |client, start, len| {
            if len > 0 {
                deletes.push((client, start, start.saturating_add(len)));
            }
        },
    )?;
    if bad {
        return Err(Refusal::Origin);
    }
    for (client, begin) in walked.begins {
        if begin != u64::from(before_sv.get(&ClientID::new(client))) {
            return Ok(None);
        }
    }
    Ok(Some((blocks, deletes)))
}

struct PendingRun<'bytes> {
    client_id: u64,
    blocks: VecDeque<ParsedBlock<'bytes>>,
    clock: u32,
    started: bool,
    stacked: bool,
}

pub(super) fn order_new_blocks<'bytes>(
    cache: &ReadingCache,
    blocks: Vec<ParsedBlock<'bytes>>,
) -> Option<Vec<ParsedBlock<'bytes>>> {
    if blocks.len() <= 1 || blocks.iter().all(|b| b.client == blocks[0].client) {
        return Some(blocks);
    }
    let total = blocks.len();
    let mut by_client: HashMap<u64, VecDeque<ParsedBlock<'bytes>>> = HashMap::new();
    for block in blocks {
        by_client.entry(block.client).or_default().push_back(block);
    }
    let mut runs: Vec<PendingRun<'bytes>> = by_client
        .into_iter()
        .map(|(client_id, blocks)| {
            let clock = cache
                .client_map
                .get(&client_id)
                .map_or(0, |&idx| cache.runs[index(idx)].end_clock);
            PendingRun {
                client_id,
                blocks,
                clock,
                started: false,
                stacked: false,
            }
        })
        .collect();
    runs.sort_unstable_by_key(|run| run.client_id);
    let run_map: HashMap<u64, usize> = runs
        .iter()
        .enumerate()
        .map(|(idx, run)| (run.client_id, idx))
        .collect();
    let mut order: Vec<usize> = (0..runs.len()).collect();
    let mut stack: Vec<(usize, ParsedBlock<'bytes>)> = Vec::new();
    let mut ordered = Vec::with_capacity(total);
    let mut latest: Option<usize> = None;

    loop {
        let mut cur = match stack.pop() {
            Some((r_idx, block)) => {
                runs[r_idx].stacked = false;
                (r_idx, block)
            }
            None => loop {
                if let Some(r_idx) = latest
                    && let Some(block) = runs[r_idx].blocks.pop_front()
                {
                    break (r_idx, block);
                }
                let Some(r_idx) = order.pop() else {
                    return (ordered.len() == total).then_some(ordered);
                };
                runs[r_idx].started = true;
                latest = Some(r_idx);
            },
        };

        while let Some(missing_run) = first_missing_run(&cur.1, &run_map, &runs) {
            runs[cur.0].stacked = true;
            stack.push(cur);
            let target = &mut runs[missing_run];
            if target.started || target.stacked {
                return None;
            }
            let block = target.blocks.pop_front()?;
            cur = (missing_run, block);
        }

        runs[cur.0].clock = cur.1.end;
        ordered.push(cur.1);
    }
}

fn first_missing_run(
    block: &ParsedBlock<'_>,
    run_map: &HashMap<u64, usize>,
    runs: &[PendingRun<'_>],
) -> Option<usize> {
    let parent_id = match block.parent {
        Some(Parent::Change(id)) => Some(id),
        _ => None,
    };
    [block.left, block.right, parent_id]
        .into_iter()
        .flatten()
        .find_map(|(dep_c, dep_k)| {
            let &r_idx = run_map.get(&dep_c)?;
            (clock(dep_k) >= runs[r_idx].clock).then_some(r_idx)
        })
}

/// Per-client sorted, merged deletion intervals for `O(log D)` overlap queries.
pub(super) struct DeleteIndex(HashMap<u64, Vec<(u32, u32)>>);

impl DeleteIndex {
    pub(super) fn of(deletes: &[(u64, u32, u32)]) -> Self {
        if deletes.is_empty() {
            return Self(HashMap::new());
        }
        let mut by: HashMap<u64, Vec<(u32, u32)>> = HashMap::new();
        for &(client, start, end) in deletes {
            if start < end {
                by.entry(client).or_default().push((start, end));
            }
        }
        for ranges in by.values_mut() {
            ranges.sort_unstable();
            ranges.dedup_by(|next, kept| {
                (next.0 <= kept.1)
                    .then(|| kept.1 = kept.1.max(next.1))
                    .is_some()
            });
        }
        Self(by)
    }

    pub(super) fn overlaps(&self, client: u64, begin: u32, end: u32) -> bool {
        let Some(ranges) = self.0.get(&client) else {
            return false;
        };
        let at = ranges.partition_point(|&(_, de)| de <= begin);
        ranges.get(at).is_some_and(|&(ds, _)| ds < end)
    }
}
