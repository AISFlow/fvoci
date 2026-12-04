//! Pure Rust bounded `.xlsx` workbook importer for `ContainerKind::Trip`.
//!
//! Maps parsed OOXML sheets (via [`ooxml`]) across Korean and English headers into a
//! [`TripImportBundle`] and persists all 4 tabs atomically inside a single database transaction.
//!
//! Each row is read as the body of the API's create of its kind would be and checked by
//! the same `validate`: a refused row is skipped with a warning, a list takes no more rows
//! than a trip holds ([`TripList::max_rows`]), and the warnings are bounded.

mod ooxml;
mod plan_rows;
mod prep_rows;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use fvoci_model::{
    Refusals, TRIP_MAX_PRINCIPLES, TRIP_MAX_TITLE_CHARS, TripImportResult, TripList, TripSettings,
    TripSettingsUpdate, shown_name,
};
use fvoci_store::{ExternalGeoDefault, TripImportBundle};

use self::ooxml::{ParsedSheet, Workbook, XlsxCell, parse_cell_date, read_workbook_sheets};
use super::App;
use crate::error::AppError;

/// Maximum compressed `.xlsx` request payload size (32 MiB).
pub const MAX_XLSX_UPLOAD_BYTES: usize = 32 * 1024 * 1024;

struct ParsedWorkbook {
    bundle: TripImportBundle,
    warnings: Vec<String>,
}

impl App {
    /// Parses a bounded `.xlsx` workbook and atomically creates a `ContainerKind::Trip`
    /// container populated across all 4 tabs inside `workspace_id`.
    ///
    /// The import takes one of the user's import places ([`Self::start_import`]), as an
    /// archive's does, and holds it until the parse has ended and the trip is stored, even
    /// when the request goes away meanwhile.
    ///
    /// # Errors
    ///
    /// Returns 413 if `bytes` exceeds [`MAX_XLSX_UPLOAD_BYTES`], 429 if the user or the
    /// server has as many imports running as it may, 422 if the `.xlsx` file is corrupt,
    /// empty, missing a workbook, or exceeds ZIP-bomb decompression bounds, or store errors.
    pub async fn import_trip_xlsx(
        &self,
        workspace_id: &str,
        user_id: &str,
        bytes: Vec<u8>,
        fallback_title: String,
    ) -> Result<TripImportResult, AppError> {
        if bytes.len() > MAX_XLSX_UPLOAD_BYTES {
            return Err(AppError::payload_too_large(
                u64::try_from(MAX_XLSX_UPLOAD_BYTES).unwrap_or(u64::MAX),
            ));
        }
        let slot = self.start_import(user_id)?;
        let external_geo = if self.store().is_own_space().await? {
            ExternalGeoDefault::Blocked
        } else {
            ExternalGeoDefault::Allowed
        };
        // The parse holds the place: a request dropped meanwhile does not free it while
        // the parse still holds the workbook's memory.
        let (parsed, _slot) = tokio::task::spawn_blocking(move || {
            (
                parse_xlsx_to_bundle(&bytes, &fallback_title, external_geo),
                slot,
            )
        })
        .await
        .map_err(|err| AppError::internal(format_args!("xlsx parser task panicked: {err}")))?;
        let parsed = parsed?;

        let (container, counts) = self
            .store()
            .import_trip_bundle(workspace_id, user_id, &parsed.bundle)
            .await?;
        self.add_containers_to_default_category(
            user_id,
            workspace_id,
            std::slice::from_ref(&container.id),
        )
        .await?;
        let app = self.clone();
        let created = container.clone();
        self.spawn_background(async move {
            app.ws()
                .broadcast_container_change(&created.workspace_id, &created)
                .await;
        });
        Ok(TripImportResult {
            container,
            counts,
            warnings: parsed.warnings,
        })
    }
}

fn parse_xlsx_to_bundle(
    bytes: &[u8],
    fallback_title: &str,
    external_geo: ExternalGeoDefault,
) -> Result<ParsedWorkbook, AppError> {
    let book = read_workbook_sheets(bytes, |name| sheet_kind(name).is_some())?;
    Ok(map_sheets_to_bundle(&book, fallback_title, external_geo))
}

/// What a sheet holds, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SheetKind {
    Settings,
    Travelers,
    Stops,
    Wishlist,
    Bookings,
    Expenses,
    Packing,
    Tasks,
    Contacts,
}

/// The names of each kind of sheet, asked in this order: the packing list (`준비물`)
/// before the tasks (`준비`), whose name it holds.
const SHEET_NAMES: [(SheetKind, &[&str]); 9] = [
    (
        SheetKind::Settings,
        &["설정", "요약", "기본", "overview", "settings", "summary"],
    ),
    (
        SheetKind::Travelers,
        &["동행", "인원", "참가", "traveler", "people"],
    ),
    (
        SheetKind::Stops,
        &["일정", "동선", "itinerary", "schedule", "stop"],
    ),
    (
        SheetKind::Wishlist,
        &["후보", "플랜b", "plan b", "wishlist", "backup", "보관"],
    ),
    (
        SheetKind::Bookings,
        &[
            "예약", "항공", "숙소", "렌터", "booking", "flight", "lodging",
        ],
    ),
    (
        SheetKind::Expenses,
        &[
            "경비",
            "가계부",
            "지출",
            "정산",
            "expense",
            "budget",
            "cost",
        ],
    ),
    (SheetKind::Packing, &["패킹", "짐", "준비물", "packing"]),
    (SheetKind::Tasks, &["할일", "준비", "task", "todo"]),
    (
        SheetKind::Contacts,
        &["비상", "연락처", "contact", "emergency"],
    ),
];

fn sheet_kind(name: &str) -> Option<SheetKind> {
    let key = name.trim().to_ascii_lowercase();
    SHEET_NAMES
        .iter()
        .find(|(_, names)| matches_any(&key, names))
        .map(|(kind, _)| *kind)
}

fn map_sheets_to_bundle(
    book: &Workbook,
    fallback_title: &str,
    external_geo: ExternalGeoDefault,
) -> ParsedWorkbook {
    let mut bundle = TripImportBundle {
        title: if fallback_title.trim().is_empty() {
            "Imported Trip".to_owned()
        } else {
            fallback_title.trim().to_owned()
        },
        settings: TripSettings {
            allow_external_geo: matches!(external_geo, ExternalGeoDefault::Allowed),
            ..TripSettings::default()
        },
        travelers: Vec::new(),
        stops: Vec::new(),
        wishlist: Vec::new(),
        bookings: Vec::new(),
        expenses: Vec::new(),
        tasks: Vec::new(),
        packing_items: Vec::new(),
        contacts: Vec::new(),
    };
    let mut warnings = Warnings::default();
    let mut expense_sheets = Vec::new();
    for sheet in &book.sheets {
        let w = &mut warnings;
        match sheet_kind(&sheet.name) {
            Some(SheetKind::Settings) => import_settings_sheet(sheet, &mut bundle, w),
            Some(SheetKind::Travelers) => {
                plan_rows::import_travelers(sheet, &mut bundle.travelers, w);
            }
            Some(SheetKind::Stops) => plan_rows::import_stops(sheet, &mut bundle.stops, w),
            Some(SheetKind::Wishlist) => {
                plan_rows::import_wishlist(sheet, &mut bundle.wishlist, w);
            }
            Some(SheetKind::Bookings) => {
                plan_rows::import_bookings(sheet, &mut bundle.bookings, w);
            }
            Some(SheetKind::Expenses) => expense_sheets.push(sheet),
            Some(SheetKind::Packing) => {
                prep_rows::import_packing(sheet, &mut bundle.packing_items, w);
            }
            Some(SheetKind::Tasks) => prep_rows::import_tasks(sheet, &mut bundle.tasks, w),
            Some(SheetKind::Contacts) => {
                prep_rows::import_contacts(sheet, &mut bundle.contacts, w);
            }
            None => {}
        }
    }
    for sheet in expense_sheets {
        prep_rows::import_expenses(sheet, &mut bundle, &mut warnings);
    }
    // After what was left out of the sheets read, which says more.
    for name in &book.skipped {
        warnings.push(format!("skipped unrecognized sheet: {}", shown_name(name)));
    }
    infer_trip_dates_from_stops(&mut bundle);
    ParsedWorkbook {
        bundle,
        warnings: warnings.finish(),
    }
}

/// The most warnings an import answers with; past them it says how many more there were.
const MAX_WARNINGS: usize = 50;

/// The warnings of an import, bounded by [`MAX_WARNINGS`].
#[derive(Debug, Default)]
struct Warnings {
    list: Vec<String>,
    more: usize,
    full: HashSet<TripList>,
}

impl Warnings {
    fn push(&mut self, warning: String) {
        if self.list.len() < MAX_WARNINGS {
            self.list.push(warning);
        } else {
            self.more = self.more.saturating_add(1);
        }
    }

    /// Whether data row `index` of `sheet` goes into `list`, which holds `held` rows
    /// already: a row the create's `validate` refuses is skipped with a warning, and so
    /// is every row once the list holds as many as a trip may, with one warning a list.
    fn admit(
        &mut self,
        sheet: &ParsedSheet,
        index: usize,
        list: TripList,
        held: usize,
        checked: Result<(), Refusals>,
    ) -> bool {
        if held >= list.max_rows() {
            if self.full.insert(list) {
                self.push(format!(
                    "{}: only the first {} rows are imported",
                    list.as_str(),
                    list.max_rows()
                ));
            }
            return false;
        }
        if let Err(refused) = checked {
            self.push(format!(
                "{} row {}: skipped ({refused})",
                shown_name(&sheet.name),
                index + 1
            ));
            return false;
        }
        true
    }

    fn finish(mut self) -> Vec<String> {
        if self.more > 0 {
            self.list.push(format!("…and {} more warnings", self.more));
        }
        self.list
    }
}

fn matches_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn header_map(row: &[XlsxCell]) -> HashMap<String, usize> {
    row.iter()
        .enumerate()
        .filter(|(_, c)| !c.text.is_empty())
        .map(|(i, c)| (c.text.trim().to_ascii_lowercase(), i))
        .collect()
}

fn find_col(headers: &HashMap<String, usize>, aliases: &[&str]) -> Option<usize> {
    for alias in aliases {
        if let Some(&idx) = headers.get(*alias) {
            return Some(idx);
        }
    }
    for (k, &idx) in headers {
        if aliases.iter().any(|a| k.contains(a)) {
            return Some(idx);
        }
    }
    None
}

fn cell_at(row: &[XlsxCell], idx: Option<usize>) -> Option<&XlsxCell> {
    idx.and_then(|i| row.get(i))
}

fn text_at(row: &[XlsxCell], idx: Option<usize>) -> String {
    cell_at(row, idx).map_or_default(|c| c.text.to_string())
}

/// The `sortOrder` of data row `index`.
fn row_order(index: usize) -> i32 {
    i32::try_from(index + 1).unwrap_or(i32::MAX)
}

/// A three-letter currency code, upper-cased, if `text` is one.
fn currency_code(text: &str) -> Option<String> {
    let code = text.trim();
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic()))
        .then(|| code.to_ascii_uppercase())
}

fn import_settings_sheet(sheet: &ParsedSheet, bundle: &mut TripImportBundle, w: &mut Warnings) {
    let mut update = TripSettingsUpdate::default();
    let mut rates: BTreeMap<String, f64> = BTreeMap::new();
    let mut principles: Vec<String> = Vec::new();
    for row in &sheet.rows {
        if row.len() < 2 {
            continue;
        }
        let key = row[0].text.trim().to_ascii_lowercase();
        let val = &row[1];
        if matches_any(&key, &["제목", "여행명", "title", "name"]) && !val.text.is_empty() {
            let title = val.text.trim();
            if title.chars().count() <= TRIP_MAX_TITLE_CHARS {
                title.clone_into(&mut bundle.title);
            } else {
                w.push(format!(
                    "settings: the title is longer than {TRIP_MAX_TITLE_CHARS} characters"
                ));
            }
        } else if matches_any(&key, &["시작", "출발", "start"]) {
            update.start_date = parse_cell_date(val);
        } else if matches_any(&key, &["종료", "귀국", "end"]) {
            update.end_date = parse_cell_date(val);
        } else if matches_any(
            &key,
            &["기준통화", "정산통화", "home_currency", "home currency"],
        ) {
            update.home_currency = currency_code(&val.text);
        } else if matches_any(
            &key,
            &["현지통화", "기본통화", "trip_currency", "default currency"],
        ) {
            update.default_trip_currency = currency_code(&val.text);
        } else if matches_any(&key, &["환율", "rate"]) {
            for pair in val.text.split([',', ';']) {
                // A rate that is no rate is passed over, not the sheet with it.
                if let Some((cur, num)) = pair.split_once(['=', ':'])
                    && let Some(code) = currency_code(cur)
                    && let Ok(rate) = num.trim().parse::<f64>()
                    && rate.is_finite()
                    && rate > 0.0
                {
                    rates.insert(code, rate);
                }
            }
        } else if matches_any(&key, &["원칙", "principle"])
            && !val.text.is_empty()
            && principles.len() < TRIP_MAX_PRINCIPLES
        {
            principles.push(val.text.to_string());
        }
    }
    update.exchange_rates = (!rates.is_empty()).then_some(rates);
    update.principles = (!principles.is_empty()).then_some(principles);
    if let Err(refused) = update.validate() {
        w.push(format!("settings: skipped ({refused})"));
        return;
    }
    let settings = &mut bundle.settings;
    settings.start_date = update.start_date.or(settings.start_date.take());
    settings.end_date = update.end_date.or(settings.end_date.take());
    if let Some(home) = update.home_currency {
        settings.home_currency = home;
    }
    if let Some(trip) = update.default_trip_currency {
        settings.default_trip_currency = trip;
    }
    if let Some(rates) = update.exchange_rates {
        settings.exchange_rates = rates;
    }
    if let Some(principles) = update.principles {
        settings.principles = principles;
    }
}

fn infer_trip_dates_from_stops(bundle: &mut TripImportBundle) {
    if bundle.settings.start_date.is_none()
        && let Some(min_date) = bundle.stops.iter().map(|s| s.day_date.as_str()).min()
    {
        bundle.settings.start_date = Some(min_date.to_owned());
    }
    if bundle.settings.end_date.is_none()
        && let Some(max_date) = bundle.stops.iter().map(|s| s.day_date.as_str()).max()
    {
        bundle.settings.end_date = Some(max_date.to_owned());
    }
}
