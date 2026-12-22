//! 固定費・サブスクの自動検出とマーク管理。
//!
//! DB から直近 6 か月の支出明細を読み込み、判定そのものは純粋関数
//! (`detect_recurring_payments`) で行う。

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionStatus};
use crate::shop_name::normalize_shop_name;
use crate::time::{format_date, format_datetime, now_jst, parse_date_db, parse_datetime_db};

/// 判定対象とする直近の月数。
pub const RECURRING_LOOKBACK_MONTHS: i32 = 6;
/// 通常判定で参照する直近の月数。
pub const RECENT_WINDOW_MONTHS: i32 = 4;
/// 直近 4 か月のうち必要な最小出現月数。
pub const MIN_MONTHS_IN_RECENT_4: usize = 3;
/// 利用日の「日」の許容ばらつき(基準日に対して前後 5 日 = 合計幅 10 日以内)。
pub const DAY_VARIATION_TOLERANCE_DAYS: u32 = 5;
/// 固定費(`FIXED`)として許容する金額ばらつきの上限(平均の ±30%)。
pub const FIXED_AMOUNT_VARIATION_PERCENT: i128 = 30;
/// 「止まったかもしれない」と判定する猶予日数(次の予定日から 7 日超)。
pub const POSSIBLY_STOPPED_GRACE_DAYS: i64 = 7;
/// マークのメモの最大文字数。
pub const MAX_RECURRING_MEMO_LEN: usize = 500;

/// 定期的な支払いの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecurringKind {
    /// 金額が毎回同じサブスクリプション。
    Subscription,
    /// 金額のばらつきが平均の ±30% 以内の固定費(光熱費など)。
    Fixed,
}

/// 固定費に対する利用者のマーク状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecurringMarkStatus {
    /// 必要。
    Keep,
    /// 解約予定。
    CancelPlanned,
    /// 固定費ではない(集計から除く)。
    Ignore,
}

impl RecurringMarkStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "KEEP",
            Self::CancelPlanned => "CANCEL_PLANNED",
            Self::Ignore => "IGNORE",
        }
    }

    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "KEEP" => Ok(Self::Keep),
            "CANCEL_PLANNED" => Ok(Self::CancelPlanned),
            "IGNORE" => Ok(Self::Ignore),
            _ => Err(KakeiboError::Validation(
                "状態は必要(KEEP)・解約予定(CANCEL_PLANNED)・固定費ではない(IGNORE)から選んでください。"
                    .to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "KEEP" => Ok(Self::Keep),
            "CANCEL_PLANNED" => Ok(Self::CancelPlanned),
            "IGNORE" => Ok(Self::Ignore),
            _ => Err(KakeiboError::DataIntegrity(
                "固定費マークの状態値が不正です。".to_string(),
            )),
        }
    }
}

/// DB に保存された固定費マーク 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringMark {
    pub id: i64,
    pub shop_key: String,
    pub status: RecurringMarkStatus,
    pub memo: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// マーク保存(作成または更新)の入力。
#[derive(Debug, Clone)]
pub struct UpsertRecurringMarkInput {
    pub shop_key: String,
    pub status: RecurringMarkStatus,
    pub memo: Option<String>,
}

/// 純粋関数に渡す支出明細の最小表現。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringExpenseRecord {
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    pub shop_name_normalized: String,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub payment_method: PaymentMethod,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
}

/// 検出された定期的な支払い 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringPayment {
    pub shop_key: String,
    pub shop_name: String,
    pub kind: RecurringKind,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub payment_method: PaymentMethod,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub monthly_average: i64,
    pub annual_estimate: i64,
    pub latest_date: NaiveDate,
    pub next_expected_on: NaiveDate,
    pub occurrence_months: usize,
    pub is_new: bool,
    pub is_possibly_stopped: bool,
    pub mark_status: RecurringMarkStatus,
    pub memo: Option<String>,
}

/// 固定費・サブスクの検出結果と集計サマリー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringSummary {
    pub as_of: NaiveDate,
    /// 毎月の固定費の合計(IGNORE を除く)。
    pub monthly_total: i64,
    /// 年間の見込み合計(IGNORE を除く)。
    pub annual_total: i64,
    /// うち解約予定(CANCEL_PLANNED)の月額合計。
    pub cancel_planned_monthly_total: i64,
    /// うち解約予定(CANCEL_PLANNED)の年間見込み合計。
    pub cancel_planned_annual_total: i64,
    /// IGNORE を除いた固定費件数。
    pub active_count: usize,
    /// 解約予定の件数。
    pub cancel_planned_count: usize,
    /// 検出された固定費・サブスクの一覧(年間見込みの大きい順)。
    pub items: Vec<RecurringPayment>,
    /// 「止まったかもしれない」支払いの一覧(IGNORE を除く、年間見込みの大きい順)。
    pub possibly_stopped_items: Vec<RecurringPayment>,
}

#[derive(Debug, FromRow)]
struct RecurringTxRow {
    used_on: String,
    amount: i64,
    shop_name: String,
    shop_name_normalized: String,
    category_id: i64,
    category_name: String,
    category_color: String,
    payment_method: String,
    card_id: Option<i64>,
    card_name: Option<String>,
}

#[derive(Debug, FromRow)]
struct RecurringMarkRow {
    id: i64,
    shop_key: String,
    status: String,
    memo: Option<String>,
    created_at: String,
    updated_at: String,
}

impl TryFrom<RecurringMarkRow> for RecurringMark {
    type Error = KakeiboError;

    fn try_from(row: RecurringMarkRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            shop_key: row.shop_key,
            status: RecurringMarkStatus::parse_db(&row.status)?,
            memo: row.memo,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

/// `(year, month)` を指定した月数だけ前後に移動する。
fn shift_ym(year: i32, month: u32, delta_months: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta_months;
    let next_year = total.div_euclid(12);
    let next_month = (total.rem_euclid(12) + 1) as u32;
    (next_year, next_month)
}

/// 指定年月の最終日(28〜31)を返す。
fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = shift_ym(year, month, 1);
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map_or(28, |d| d.day())
}

/// 日付の 1 か月後を返す(月末は翌月末に丸める)。
pub fn add_one_month(date: NaiveDate) -> NaiveDate {
    let (next_year, next_month) = shift_ym(date.year(), date.month(), 1);
    let max_day = days_in_month(next_year, next_month);
    let day = date.day().min(max_day);
    NaiveDate::from_ymd_opt(next_year, next_month, day).unwrap_or(date)
}

/// 日付(1〜31)の集合が 31 日周期の円環上で占める最小弧長(幅)を返す。
///
/// すべての利用日が「ある基準日の前後 5 日以内(±5 日)」に収まることは、
/// この円環上の幅が `10` 以下であることと同値であり、月末・月初のまたぎ(例: 30日・31日・1日)も自然に扱える。
fn circular_day_span(days: &[u32]) -> u32 {
    if days.len() <= 1 {
        return 0;
    }
    let mut sorted: Vec<u32> = days.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() <= 1 {
        return 0;
    }

    let mut max_gap = 0u32;
    for pair in sorted.windows(2) {
        max_gap = max_gap.max(pair[1] - pair[0]);
    }
    // 31 日周期で末尾から先頭へ折り返すギャップ
    let wrap_gap = (31 - sorted[sorted.len() - 1]) + sorted[0];
    max_gap = max_gap.max(wrap_gap);

    31u32.saturating_sub(max_gap)
}

/// 金額一覧から `SUBSCRIPTION` / `FIXED` / 対象外(`None`) を整数演算で判定する。
fn classify_amounts(amounts: &[i64]) -> Option<(RecurringKind, i64)> {
    if amounts.len() < 2 {
        return None;
    }
    let min_amount = *amounts.iter().min()?;
    let max_amount = *amounts.iter().max()?;
    if min_amount <= 0 {
        return None;
    }

    let n = i128::try_from(amounts.len()).ok()?;
    let sum: i128 = amounts.iter().map(|&a| i128::from(a)).sum();
    // 四捨五入(整数演算)
    let rounded_avg = i64::try_from((sum * 2 + n) / (2 * n)).ok()?;

    if min_amount == max_amount {
        return Some((RecurringKind::Subscription, rounded_avg));
    }

    // すべての金額が平均の ±30% 以内: |100 * n * a_i - 100 * sum| <= 30 * sum
    let limit = FIXED_AMOUNT_VARIATION_PERCENT * sum;
    let within_tolerance = amounts.iter().all(|&a| {
        let diff = (100 * n * i128::from(a) - 100 * sum).abs();
        diff <= limit
    });

    if within_tolerance {
        Some((RecurringKind::Fixed, rounded_avg))
    } else {
        None
    }
}

/// 支出明細一覧と既存マークから固定費・サブスクを検出する(純粋関数)。
pub fn detect_recurring_payments(
    records: &[RecurringExpenseRecord],
    marks: &HashMap<String, (RecurringMarkStatus, Option<String>)>,
    today: NaiveDate,
) -> RecurringSummary {
    let today_ym = (today.year(), today.month());
    let six_months: Vec<(i32, u32)> = (-(RECURRING_LOOKBACK_MONTHS - 1)..=0)
        .map(|delta| shift_ym(today_ym.0, today_ym.1, delta))
        .collect();
    let window_start =
        NaiveDate::from_ymd_opt(six_months[0].0, six_months[0].1, 1).unwrap_or(today);

    // 1. 直近 6 か月(window_start ..= today)の明細を正規化店名でグループ化
    let mut groups: BTreeMap<&str, Vec<&RecurringExpenseRecord>> = BTreeMap::new();
    for rec in records {
        if rec.used_on < window_start || rec.used_on > today {
            continue;
        }
        if rec.shop_name_normalized.is_empty() {
            continue;
        }
        groups
            .entry(rec.shop_name_normalized.as_str())
            .or_default()
            .push(rec);
    }

    let mut items = Vec::new();
    let mut possibly_stopped_items = Vec::new();

    for (shop_key, mut txs) in groups {
        txs.sort_by_key(|t| t.used_on);

        // 月ごとの出現回数を数える。同じ月に 2 回以上ある店は固定費ではない
        let mut by_month: BTreeMap<(i32, u32), Vec<&RecurringExpenseRecord>> = BTreeMap::new();
        for tx in &txs {
            by_month
                .entry((tx.used_on.year(), tx.used_on.month()))
                .or_default()
                .push(tx);
        }
        if by_month.len() < 2 || by_month.values().any(|list| list.len() > 1) {
            continue;
        }

        // 利用日の「日」のばらつき(前後 5 日以内)
        let days: Vec<u32> = txs.iter().map(|t| t.used_on.day()).collect();
        if circular_day_span(&days) > DAY_VARIATION_TOLERANCE_DAYS * 2 {
            continue;
        }

        // 金額のばらつき(毎回同じ -> SUBSCRIPTION、平均の ±30% 以内 -> FIXED)
        let amounts: Vec<i64> = txs.iter().map(|t| t.amount).collect();
        let Some((kind, monthly_average)) = classify_amounts(&amounts) else {
            continue;
        };

        let Some(latest) = txs.last().copied() else {
            continue;
        };
        let next_expected_on = add_one_month(latest.used_on);
        let is_possibly_stopped =
            today > next_expected_on + Duration::days(POSSIBLY_STOPPED_GRACE_DAYS);

        // 直近 4 か月(m-3..=m0)での出現月数
        let recent4_count = six_months[2..6]
            .iter()
            .filter(|ym| by_month.contains_key(ym))
            .count();
        let has_m0 = by_month.contains_key(&six_months[5]);
        let has_m1 = by_month.contains_key(&six_months[4]);
        let has_m2 = by_month.contains_key(&six_months[3]);

        // 直近 6 か月内の過去 4 か月窓で固定費だったか(止まったかもしれない判定用)
        let prev4_a_count = six_months[1..5]
            .iter()
            .filter(|ym| by_month.contains_key(ym))
            .count();
        let prev4_b_count = six_months[0..4]
            .iter()
            .filter(|ym| by_month.contains_key(ym))
            .count();

        let (in_active_list, is_new, qualifies_stopped) = if recent4_count >= MIN_MONTHS_IN_RECENT_4
        {
            (true, false, is_possibly_stopped)
        } else if (has_m1 && has_m0) || (has_m2 && has_m1 && !is_possibly_stopped) {
            (true, true, false)
        } else if (prev4_a_count >= MIN_MONTHS_IN_RECENT_4
            || prev4_b_count >= MIN_MONTHS_IN_RECENT_4)
            && is_possibly_stopped
        {
            (false, false, true)
        } else {
            continue;
        };

        let (mark_status, memo) = marks
            .get(shop_key)
            .cloned()
            .unwrap_or((RecurringMarkStatus::Keep, None));

        let payment = RecurringPayment {
            shop_key: shop_key.to_string(),
            shop_name: latest.shop_name.clone(),
            kind,
            category_id: latest.category_id,
            category_name: latest.category_name.clone(),
            category_color: latest.category_color.clone(),
            payment_method: latest.payment_method,
            card_id: latest.card_id,
            card_name: latest.card_name.clone(),
            monthly_average,
            annual_estimate: monthly_average.saturating_mul(12),
            latest_date: latest.used_on,
            next_expected_on,
            occurrence_months: by_month.len(),
            is_new,
            is_possibly_stopped,
            mark_status,
            memo,
        };

        if in_active_list {
            items.push(payment.clone());
        }
        if qualifies_stopped && payment.mark_status != RecurringMarkStatus::Ignore {
            possibly_stopped_items.push(payment);
        }
    }

    items.sort_by(|a, b| {
        (Reverse(a.annual_estimate), a.shop_key.as_str())
            .cmp(&(Reverse(b.annual_estimate), b.shop_key.as_str()))
    });
    possibly_stopped_items.sort_by(|a, b| {
        (Reverse(a.annual_estimate), a.shop_key.as_str())
            .cmp(&(Reverse(b.annual_estimate), b.shop_key.as_str()))
    });

    let mut monthly_total: i64 = 0;
    let mut annual_total: i64 = 0;
    let mut cancel_planned_monthly_total: i64 = 0;
    let mut cancel_planned_annual_total: i64 = 0;
    let mut active_count: usize = 0;
    let mut cancel_planned_count: usize = 0;

    for item in &items {
        if item.mark_status == RecurringMarkStatus::Ignore {
            continue;
        }
        monthly_total = monthly_total.saturating_add(item.monthly_average);
        annual_total = annual_total.saturating_add(item.annual_estimate);
        active_count += 1;

        if item.mark_status == RecurringMarkStatus::CancelPlanned {
            cancel_planned_monthly_total =
                cancel_planned_monthly_total.saturating_add(item.monthly_average);
            cancel_planned_annual_total =
                cancel_planned_annual_total.saturating_add(item.annual_estimate);
            cancel_planned_count += 1;
        }
    }

    RecurringSummary {
        as_of: today,
        monthly_total,
        annual_total,
        cancel_planned_monthly_total,
        cancel_planned_annual_total,
        active_count,
        cancel_planned_count,
        items,
        possibly_stopped_items,
    }
}

/// DB から直近 6 か月の支出明細とマークを読み、固定費・サブスクの検出結果と集計を返す。
pub async fn detect_recurring_overview(
    pool: &SqlitePool,
    today: NaiveDate,
) -> Result<RecurringSummary> {
    let (start_year, start_month) = shift_ym(
        today.year(),
        today.month(),
        -(RECURRING_LOOKBACK_MONTHS - 1),
    );
    let start_date = NaiveDate::from_ymd_opt(start_year, start_month, 1).unwrap_or(today);

    let rows: Vec<RecurringTxRow> = sqlx::query_as(
        "SELECT t.used_on, t.amount, t.shop_name, t.shop_name_normalized, \
                t.category_id, c.name AS category_name, c.color AS category_color, \
                t.payment_method, t.card_id, card.name AS card_name \
         FROM transactions t \
         INNER JOIN categories c ON c.id = t.category_id \
         LEFT JOIN cards card ON card.id = t.card_id \
         WHERE t.used_on >= ? AND t.used_on <= ? \
           AND t.status NOT IN (?, ?) \
         ORDER BY t.used_on ASC, t.id ASC",
    )
    .bind(format_date(start_date))
    .bind(format_date(today))
    .bind(TransactionStatus::Discarded.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .fetch_all(pool)
    .await?;

    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        let payment_method = match row.payment_method.as_str() {
            "CASH" => PaymentMethod::Cash,
            "CARD" => PaymentMethod::Card,
            _ => {
                return Err(KakeiboError::DataIntegrity(
                    "支払方法の値が不正です。".to_string(),
                ));
            }
        };
        records.push(RecurringExpenseRecord {
            used_on: parse_date_db(&row.used_on)?,
            amount: row.amount,
            shop_name: row.shop_name,
            shop_name_normalized: row.shop_name_normalized,
            category_id: row.category_id,
            category_name: row.category_name,
            category_color: row.category_color,
            payment_method,
            card_id: row.card_id,
            card_name: row.card_name,
        });
    }

    let mark_rows: Vec<RecurringMarkRow> = sqlx::query_as(
        "SELECT id, shop_key, status, memo, created_at, updated_at FROM recurring_marks",
    )
    .fetch_all(pool)
    .await?;

    let mut marks_map: HashMap<String, (RecurringMarkStatus, Option<String>)> =
        HashMap::with_capacity(mark_rows.len());
    for row in mark_rows {
        let mark = RecurringMark::try_from(row)?;
        marks_map.insert(mark.shop_key, (mark.status, mark.memo));
    }

    Ok(detect_recurring_payments(&records, &marks_map, today))
}

/// 指定した `shop_key` のマークを取得する。
pub async fn get_recurring_mark(
    pool: &SqlitePool,
    shop_key: &str,
) -> Result<Option<RecurringMark>> {
    let key = normalize_shop_name(shop_key);
    if key.is_empty() {
        return Ok(None);
    }
    let row: Option<RecurringMarkRow> = sqlx::query_as(
        "SELECT id, shop_key, status, memo, created_at, updated_at \
         FROM recurring_marks WHERE shop_key = ?",
    )
    .bind(&key)
    .fetch_optional(pool)
    .await?;
    row.map(RecurringMark::try_from).transpose()
}

/// 固定費に対するマーク(必要 / 解約予定 / 固定費ではない)とメモを作成または更新する。
pub async fn upsert_recurring_mark(
    pool: &SqlitePool,
    input: UpsertRecurringMarkInput,
) -> Result<RecurringMark> {
    let shop_key = normalize_shop_name(&input.shop_key);
    if shop_key.is_empty() {
        return Err(KakeiboError::Validation(
            "対象の店名キーが空です。".to_string(),
        ));
    }

    let memo = match input.memo {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                if trimmed.chars().count() > MAX_RECURRING_MEMO_LEN {
                    return Err(KakeiboError::Validation(format!(
                        "メモは {MAX_RECURRING_MEMO_LEN} 文字以内で入力してください。"
                    )));
                }
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let now = format_datetime(now_jst());
    sqlx::query(
        "INSERT INTO recurring_marks (shop_key, status, memo, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?) \
         ON CONFLICT(shop_key) DO UPDATE SET \
            status = excluded.status, \
            memo = excluded.memo, \
            updated_at = excluded.updated_at",
    )
    .bind(&shop_key)
    .bind(input.status.as_str())
    .bind(&memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_recurring_mark(pool, &shop_key).await?.ok_or_else(|| {
        KakeiboError::DataIntegrity("保存した固定費マークの取得に失敗しました。".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, discard_expense, CreateManualExpenseInput};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    fn rec(used_on: NaiveDate, amount: i64, shop_name: &str) -> RecurringExpenseRecord {
        RecurringExpenseRecord {
            used_on,
            amount,
            shop_name: shop_name.to_string(),
            shop_name_normalized: normalize_shop_name(shop_name),
            category_id: 1,
            category_name: "サブスク".to_string(),
            category_color: "#3f7a8c".to_string(),
            payment_method: PaymentMethod::Card,
            card_id: Some(1),
            card_name: Some("楽天カード".to_string()),
        }
    }

    #[test]
    fn detects_3_of_4_months_subscription_and_fixed_and_rejects_outliers() {
        let today = ymd(2026, 12, 23);
        let records = vec![
            // 1) 直近4か月(9,10,11,12)のうち3か月・同額 -> SUBSCRIPTION (is_new = false)
            rec(ymd(2026, 9, 15), 1_490, "Netflix"),
            rec(ymd(2026, 10, 15), 1_490, "Netflix"),
            rec(ymd(2026, 12, 15), 1_490, "NETFLIX.COM"),
            // 2) 金額が平均の ±30% 以内(8,000 / 10,000 / 12,000 -> ±20%)、日も前後5日以内 -> FIXED
            rec(ymd(2026, 10, 10), 8_000, "東京電力"),
            rec(ymd(2026, 11, 12), 10_000, "東京電力"),
            rec(ymd(2026, 12, 14), 12_000, "東京電力"),
            // 3) 金額のばらつきが ±30% 超(5,000 / 10,000 / 15,000 -> ±50%) -> 対象外
            rec(ymd(2026, 10, 10), 5_000, "ばらつき店"),
            rec(ymd(2026, 11, 10), 10_000, "ばらつき店"),
            rec(ymd(2026, 12, 10), 15_000, "ばらつき店"),
            // 4) 日のばらつきが前後5日超(1日, 15日, 25日) -> 対象外
            rec(ymd(2026, 10, 1), 3_000, "不定期日店"),
            rec(ymd(2026, 11, 15), 3_000, "不定期日店"),
            rec(ymd(2026, 12, 25), 3_000, "不定期日店"),
            // 5) 同じ月に2回ある -> 対象外
            rec(ymd(2026, 10, 5), 1_000, "月二回ショップ"),
            rec(ymd(2026, 11, 5), 1_000, "月二回ショップ"),
            rec(ymd(2026, 11, 6), 1_000, "月二回ショップ"),
            rec(ymd(2026, 12, 5), 1_000, "月二回ショップ"),
        ];

        // NOTE: "NETFLIX.COM" は別正規化キーになるので "Netflix" に揃えて 3 か月にする
        let mut records = records;
        records[2].shop_name = "Ｎｅｔｆｌｉｘ".to_string();
        records[2].shop_name_normalized = normalize_shop_name("Ｎｅｔｆｌｉｘ");

        let summary = detect_recurring_payments(&records, &HashMap::new(), today);
        assert_eq!(summary.items.len(), 2);

        // 年間見込みの大きい順: 東京電力(10,000*12=120,000) -> Netflix(1,490*12=17,880)
        assert_eq!(summary.items[0].shop_key, "東京電力");
        assert_eq!(summary.items[0].kind, RecurringKind::Fixed);
        assert_eq!(summary.items[0].monthly_average, 10_000);
        assert_eq!(summary.items[0].annual_estimate, 120_000);
        assert!(!summary.items[0].is_new);
        assert_eq!(summary.items[0].next_expected_on, ymd(2027, 1, 14));

        assert_eq!(summary.items[1].shop_key, "netflix");
        assert_eq!(summary.items[1].shop_name, "Ｎｅｔｆｌｉｘ"); // 直近の元の店名
        assert_eq!(summary.items[1].kind, RecurringKind::Subscription);
        assert_eq!(summary.items[1].monthly_average, 1_490);
        assert_eq!(summary.items[1].annual_estimate, 17_880);
        assert_eq!(summary.items[1].occurrence_months, 3);
        assert!(!summary.items[1].is_new);

        assert_eq!(summary.monthly_total, 11_490);
        assert_eq!(summary.annual_total, 137_880);
    }

    #[test]
    fn detects_new_2_consecutive_months_and_month_end_day_wrap() {
        let today = ymd(2026, 12, 23);
        let records = vec![
            // 直近2か月連続(11月・12月) -> is_new = true
            rec(ymd(2026, 11, 20), 980, "Spotify"),
            rec(ymd(2026, 12, 20), 980, "Spotify"),
            // 月末〜月初をまたぐ前後5日以内(9/30, 10/31, 11/30, 12/1)
            rec(ymd(2026, 9, 30), 5_500, "月末クラウド"),
            rec(ymd(2026, 10, 31), 5_500, "月末クラウド"),
            rec(ymd(2026, 11, 30), 5_500, "月末クラウド"),
            rec(ymd(2026, 12, 1), 5_500, "月末クラウド"),
            // 2か月だけだが 8月・9月(古くて止まっている) -> 対象外
            rec(ymd(2026, 8, 10), 1_200, "古い2か月"),
            rec(ymd(2026, 9, 10), 1_200, "古い2か月"),
        ];

        let summary = detect_recurring_payments(&records, &HashMap::new(), today);
        assert_eq!(summary.items.len(), 2);

        let cloud = summary
            .items
            .iter()
            .find(|i| i.shop_key == "月末クラウド")
            .expect("月末クラウド検出");
        assert!(!cloud.is_new);
        assert_eq!(cloud.occurrence_months, 4);

        let spotify = summary
            .items
            .iter()
            .find(|i| i.shop_key == "spotify")
            .expect("Spotify 新規検出");
        assert!(spotify.is_new);
        assert_eq!(spotify.occurrence_months, 2);
        assert_eq!(spotify.next_expected_on, ymd(2027, 1, 20));
    }

    #[test]
    fn detects_possibly_stopped_after_7_days_past_next_expected_date() {
        let records = vec![
            rec(ymd(2026, 9, 10), 1_980, "動画サービス"),
            rec(ymd(2026, 10, 10), 1_980, "動画サービス"),
            rec(ymd(2026, 11, 10), 1_980, "動画サービス"),
        ];

        // 次の予定日は 2026-12-10。7日後の 12/17 時点ではまだ「止まったかもしれない」にならない
        let on_day_7 = detect_recurring_payments(&records, &HashMap::new(), ymd(2026, 12, 17));
        assert_eq!(on_day_7.items.len(), 1);
        assert!(!on_day_7.items[0].is_possibly_stopped);
        assert!(on_day_7.possibly_stopped_items.is_empty());

        // 8日後の 12/18 時点では「止まったかもしれない」に入る
        let on_day_8 = detect_recurring_payments(&records, &HashMap::new(), ymd(2026, 12, 18));
        assert_eq!(on_day_8.items.len(), 1);
        assert!(on_day_8.items[0].is_possibly_stopped);
        assert_eq!(on_day_8.possibly_stopped_items.len(), 1);
        assert_eq!(on_day_8.possibly_stopped_items[0].shop_key, "動画サービス");

        // IGNORE マークがついているものは「止まったかもしれない」にも集計にも出さない
        let mut marks = HashMap::new();
        marks.insert(
            "動画サービス".to_string(),
            (
                RecurringMarkStatus::Ignore,
                Some("固定費ではない".to_string()),
            ),
        );
        let ignored = detect_recurring_payments(&records, &marks, ymd(2026, 12, 18));
        assert_eq!(ignored.monthly_total, 0);
        assert_eq!(ignored.annual_total, 0);
        assert!(ignored.possibly_stopped_items.is_empty());
    }

    #[tokio::test]
    async fn groups_across_different_cards_excludes_discarded_and_needs_review_and_applies_marks() {
        let pool = open_in_memory().await.expect("メモリDB");
        let categories = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let sub_cat = categories
            .iter()
            .find(|c| c.name == "サブスク")
            .expect("サブスクカテゴリ");

        let card_a = create_card(
            &pool,
            CreateCardInput {
                name: "楽天カード".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カードA");
        let card_b = create_card(
            &pool,
            CreateCardInput {
                name: "JCBカード".to_string(),
                issuer: CardIssuer::Jcb,
                kind: CardKind::Credit,
                closing_day: 15,
                payment_day: 10,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カードB");

        // 同じ店を途中でカード変更(card_a -> card_b)しても 1 グループにまとまる
        for (date, cid, raw_name) in [
            (ymd(2026, 10, 5), card_a.id, "Netflix"),
            (ymd(2026, 11, 5), card_a.id, "NETFLIX"),
            (
                ymd(2026, 12, 5),
                card_b.id,
                "Netflix Japan", /* 後で揃える */
            ),
        ] {
            let name = if raw_name == "Netflix Japan" {
                "ｎｅｔｆｌｉｘ"
            } else {
                raw_name
            };
            create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: date,
                    amount: 1_490,
                    shop_name: name.to_string(),
                    category_id: sub_cat.id,
                    payment_method: PaymentMethod::Card,
                    card_id: Some(cid),
                    memo: None,
                },
            )
            .await
            .expect("支出追加");
        }

        // 別サブスク(Spotify) 2か月連続
        for date in [ymd(2026, 11, 10), ymd(2026, 12, 10)] {
            create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: date,
                    amount: 980,
                    shop_name: "Spotify".to_string(),
                    category_id: sub_cat.id,
                    payment_method: PaymentMethod::Cash,
                    card_id: None,
                    memo: None,
                },
            )
            .await
            .expect("Spotify追加");
        }

        // DISCARDED と NEEDS_REVIEW の明細は検出対象外
        let disc = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 5),
                amount: 1_490,
                shop_name: "Netflix".to_string(),
                category_id: sub_cat.id,
                payment_method: PaymentMethod::Card,
                card_id: Some(card_b.id),
                memo: None,
            },
        )
        .await
        .expect("取消用明細");
        discard_expense(&pool, disc.id).await.expect("取消");

        let now = format_datetime(now_jst());
        for date in ["2026-10-12", "2026-11-12", "2026-12-12"] {
            sqlx::query(
                "INSERT INTO transactions (\
                    used_on, amount, shop_name, shop_name_normalized, category_id, \
                    payment_method, card_id, source, status, review_reason, memo, \
                    created_at, updated_at, discarded_at\
                 ) VALUES (?, 3000, '要確認サブスク', '要確認サブスク', ?, 'CARD', ?, 'CSV', 'NEEDS_REVIEW', 'CSV_ONLY', NULL, ?, ?, NULL)",
            )
            .bind(date)
            .bind(sub_cat.id)
            .bind(card_a.id)
            .bind(&now)
            .bind(&now)
            .execute(&pool)
            .await
            .expect("要確認挿入");
        }

        // Netflix を解約予定、Spotify を IGNORE にマーク
        upsert_recurring_mark(
            &pool,
            UpsertRecurringMarkInput {
                shop_key: "netflix".to_string(),
                status: RecurringMarkStatus::CancelPlanned,
                memo: Some("来月解約する".to_string()),
            },
        )
        .await
        .expect("解約予定マーク");
        upsert_recurring_mark(
            &pool,
            UpsertRecurringMarkInput {
                shop_key: "spotify".to_string(),
                status: RecurringMarkStatus::Ignore,
                memo: None,
            },
        )
        .await
        .expect("IGNORE マーク");

        let overview = detect_recurring_overview(&pool, ymd(2026, 12, 23))
            .await
            .expect("検出成功");
        assert_eq!(overview.items.len(), 2);
        // 要確認サブスクは含まれない
        assert!(overview
            .items
            .iter()
            .all(|i| i.shop_key != "要確認サブスク"));

        let netflix = overview
            .items
            .iter()
            .find(|i| i.shop_key == "netflix")
            .expect("Netflix");
        assert_eq!(netflix.card_id, Some(card_b.id));
        assert_eq!(netflix.card_name.as_deref(), Some("JCBカード"));
        assert_eq!(netflix.mark_status, RecurringMarkStatus::CancelPlanned);
        assert_eq!(netflix.memo.as_deref(), Some("来月解約する"));

        // 集計: IGNORE(Spotify)は除き、Netflix のみ計上。うち解約予定も Netflix 分
        assert_eq!(overview.active_count, 1);
        assert_eq!(overview.monthly_total, 1_490);
        assert_eq!(overview.annual_total, 1_490 * 12);
        assert_eq!(overview.cancel_planned_count, 1);
        assert_eq!(overview.cancel_planned_monthly_total, 1_490);
        assert_eq!(overview.cancel_planned_annual_total, 1_490 * 12);
    }
}
