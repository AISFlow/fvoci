//! The rows of the money and preparation sheets: expenses, tasks, the packing list and
//! contacts. Each is read as the body of the API's create would be and checked by its
//! `validate`.

use fvoci_model::{
    NewTripContact, NewTripExpense, NewTripPackingItem, NewTripTask, TripContact, TripExpense,
    TripExpenseCategory, TripExpenseSplitMode, TripList, TripPackingItem, TripPackingScope,
    TripTask, currency_minor_exponent, new_id,
};
use fvoci_store::TripImportBundle;

use super::ooxml::{ParsedSheet, parse_cell_date};
use super::{
    Warnings, cell_at, currency_code, find_col, header_map, matches_any, row_order, text_at,
};

/// An amount as written (`"1,234.50"`, `"$45"`, `"₩12000"`) in minor units of `currency`.
fn amount_minor(raw: &str, currency: &str) -> Option<i64> {
    let amount_raw = raw.replace([',', ' ', '$', '₩'], "");
    let amount_major = amount_raw.parse::<f64>().ok()?;
    if !amount_major.is_finite() || amount_major < 0.0 {
        return None;
    }
    let scale = 10_f64.powi(i32::try_from(currency_minor_exponent(currency)).unwrap_or(2));
    format!("{:.0}", (amount_major * scale).round())
        .parse::<i64>()
        .ok()
}

/// Reads an expense sheet into `bundle.expenses`, after the travelers, whose names its
/// payers are matched against.
pub(super) fn import_expenses(
    sheet: &ParsedSheet,
    bundle: &mut TripImportBundle,
    w: &mut Warnings,
) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_date = find_col(&h, &["날짜", "date"]);
    let c_title = find_col(&h, &["항목", "내역", "제목", "title", "item"]).or(Some(0));
    let c_cat = find_col(&h, &["분류", "카테고리", "category"]);
    let c_payer = find_col(&h, &["결제자", "지불", "paid_by", "payer"]);
    let c_amt = find_col(&h, &["금액", "비용", "amount", "cost", "price"]);
    let c_cur = find_col(&h, &["통화", "화폐", "currency"]);
    let c_notes = find_col(&h, &["메모", "비고", "notes"]);
    let mut last_date = "2026-01-01".to_owned();
    for (i, row) in data.iter().enumerate() {
        if let Some(d) = cell_at(row, c_date).and_then(parse_cell_date) {
            last_date = d;
        }
        let title = text_at(row, c_title);
        if title.is_empty() {
            continue;
        }
        let currency = currency_code(&text_at(row, c_cur))
            .unwrap_or_else(|| bundle.settings.default_trip_currency.clone());
        let Some(amount_minor) = amount_minor(&text_at(row, c_amt), &currency) else {
            continue;
        };
        let payer_name = text_at(row, c_payer);
        let input = NewTripExpense {
            expense_date: last_date.clone(),
            category: parse_expense_category(&text_at(row, c_cat)),
            title,
            paid_by_traveler_id: bundle
                .travelers
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(&payer_name))
                .map(|t| t.id.clone()),
            amount_minor,
            currency,
            split_mode: TripExpenseSplitMode::AllActiveOnDate,
            splits: Vec::new(),
            notes: text_at(row, c_notes),
            file_ids: Vec::new(),
        };
        let held = bundle.expenses.len();
        if !w.admit(sheet, i, TripList::Expenses, held, input.validate()) {
            continue;
        }
        bundle.expenses.push(TripExpense {
            id: new_id(),
            expense_date: input.expense_date,
            category: input.category,
            title: input.title,
            paid_by_traveler_id: input.paid_by_traveler_id,
            amount_minor: input.amount_minor,
            currency: input.currency,
            split_mode: input.split_mode,
            notes: input.notes,
            ..TripExpense::default()
        });
    }
}

fn parse_expense_category(raw: &str) -> TripExpenseCategory {
    let s = raw.trim().to_ascii_lowercase();
    if matches_any(&s, &["식", "밥", "food", "meal"]) {
        TripExpenseCategory::Food
    } else if matches_any(&s, &["숙", "호텔", "lodging", "hotel"]) {
        TripExpenseCategory::Lodging
    } else if matches_any(
        &s,
        &[
            "주유",
            "기름",
            "교통",
            "렌트",
            "항공",
            "fuel",
            "gas",
            "transport",
        ],
    ) {
        TripExpenseCategory::Transport
    } else if matches_any(&s, &["티켓", "입장", "ticket"]) {
        TripExpenseCategory::Tickets
    } else if matches_any(&s, &["쇼핑", "shopping"]) {
        TripExpenseCategory::Shopping
    } else if matches_any(&s, &["보험", "비자", "insurance"]) {
        TripExpenseCategory::Insurance
    } else {
        TripExpenseCategory::Other
    }
}

/// Whether a cell says yes, in the ways a checklist does.
fn says_yes(raw: &str) -> bool {
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "true" | "y" | "yes" | "o" | "완료" | "1"
    )
}

pub(super) fn import_tasks(sheet: &ParsedSheet, out: &mut Vec<TripTask>, w: &mut Warnings) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_title = find_col(&h, &["할일", "제목", "항목", "title", "task"]).or(Some(0));
    let c_due = find_col(&h, &["기한", "마감", "due", "date"]);
    let c_cat = find_col(&h, &["단계", "시기", "분류", "category", "phase"]);
    let c_done = find_col(&h, &["완료", "done", "status"]);
    let c_notes = find_col(&h, &["메모", "notes"]);
    for (i, row) in data.iter().enumerate() {
        let title = text_at(row, c_title);
        if title.is_empty() {
            continue;
        }
        let input = NewTripTask {
            title,
            category: text_at(row, c_cat),
            due_date: cell_at(row, c_due).and_then(parse_cell_date),
            assignee_traveler_id: None,
            done: says_yes(&text_at(row, c_done)),
            notes: text_at(row, c_notes),
            sort_order: Some(row_order(i)),
        };
        if !w.admit(sheet, i, TripList::Tasks, out.len(), input.validate()) {
            continue;
        }
        out.push(TripTask {
            id: new_id(),
            title: input.title,
            category: input.category,
            due_date: input.due_date,
            done: input.done,
            notes: input.notes,
            sort_order: row_order(i),
            ..TripTask::default()
        });
    }
}

pub(super) fn import_packing(
    sheet: &ParsedSheet,
    out: &mut Vec<TripPackingItem>,
    w: &mut Warnings,
) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_title = find_col(&h, &["품목", "준비물", "제목", "title", "item"]).or(Some(0));
    let c_cat = find_col(&h, &["분류", "category"]);
    let c_scope = find_col(&h, &["구분", "공용", "scope"]);
    let c_qty = find_col(&h, &["수량", "qty", "quantity"]);
    let c_packed = find_col(&h, &["챙김", "완료", "packed", "done"]);
    for (i, row) in data.iter().enumerate() {
        let title = text_at(row, c_title);
        if title.is_empty() {
            continue;
        }
        let personal = matches_any(
            &text_at(row, c_scope).to_ascii_lowercase(),
            &["개인", "personal"],
        );
        let input = NewTripPackingItem {
            title,
            category: text_at(row, c_cat),
            scope: if personal {
                TripPackingScope::Personal
            } else {
                TripPackingScope::Shared
            },
            assignee_traveler_id: None,
            quantity: text_at(row, c_qty)
                .parse::<i32>()
                .ok()
                .filter(|&q| q >= 1)
                .unwrap_or(1),
            packed: says_yes(&text_at(row, c_packed)),
            notes: String::new(),
            sort_order: Some(row_order(i)),
        };
        if !w.admit(sheet, i, TripList::Packing, out.len(), input.validate()) {
            continue;
        }
        out.push(TripPackingItem {
            id: new_id(),
            scope: input.scope,
            category: input.category,
            title: input.title,
            quantity: input.quantity,
            packed: input.packed,
            sort_order: row_order(i),
            ..TripPackingItem::default()
        });
    }
}

pub(super) fn import_contacts(sheet: &ParsedSheet, out: &mut Vec<TripContact>, w: &mut Warnings) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_role = find_col(&h, &["구분", "분류", "역할", "category", "role"]);
    let c_name = find_col(&h, &["이름", "기관", "제목", "title", "name"]).or(Some(0));
    let c_phone = find_col(&h, &["전화", "연락처", "phone", "tel"]);
    let c_email = find_col(&h, &["이메일", "email"]);
    let c_addr = find_col(&h, &["주소", "address"]);
    let c_notes = find_col(&h, &["메모", "notes"]);
    for (i, row) in data.iter().enumerate() {
        let name = text_at(row, c_name);
        if name.is_empty() {
            continue;
        }
        let phone = text_at(row, c_phone);
        let email = text_at(row, c_email);
        let input = NewTripContact {
            name,
            role_or_label: text_at(row, c_role),
            needs_input: phone.is_empty() && email.is_empty(),
            phone,
            email,
            address: text_at(row, c_addr),
            notes: text_at(row, c_notes),
            sort_order: Some(row_order(i)),
        };
        if !w.admit(sheet, i, TripList::Contacts, out.len(), input.validate()) {
            continue;
        }
        out.push(TripContact {
            id: new_id(),
            name: input.name,
            role_or_label: input.role_or_label,
            phone: input.phone,
            email: input.email,
            address: input.address,
            notes: input.notes,
            needs_input: input.needs_input,
            sort_order: row_order(i),
            ..TripContact::default()
        });
    }
}
