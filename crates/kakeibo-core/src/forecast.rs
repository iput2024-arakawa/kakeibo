//! 引き落とし前の残高の見通し計算。
//!
//! 既定の銀行口座(ゆうちょ銀行)の残高(`last_balance` と `last_balance_on`)を起点に、
//! 「残高の日付より後 かつ 今日以降」から 60 日以内に来る
//! カード請求・ローン返済(今後の支払い)を引き、同じ期間の予定収入(`PLANNED`)を足して
//! 日付順に残高の推移と残高不足の有無を求める。

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::bank_import::get_default_bank_account;
use crate::error::{KakeiboError, Result};
use crate::income::IncomeStatus;
use crate::payment::{list_upcoming_payments, UpcomingPaymentKind};
use crate::time::{format_date, parse_date_db};

/// 残高の見通しの既定期間(今日から 60 日)。
pub const DEFAULT_FORECAST_DAYS: i64 = 60;
/// 残高の見通しで指定できる最大期間(365 日)。
pub const MAX_FORECAST_DAYS: i64 = 365;
/// 口座残高が古いとみなす経過日数(14 日以上前)。
pub const STALE_BALANCE_DAYS: i64 = 14;

/// 口座残高の鮮度(見通しの信頼度)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BalanceReliability {
    /// 残高があり、14 日未満の新しい情報。
    Fresh,
    /// 残高はあるが、14 日以上前の情報。
    Stale,
    /// 残高がまだ取り込まれていない。
    Missing,
}

/// 残高の見通しに並ぶイベントの種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ForecastEventKind {
    PlannedIncome,
    CardBilling,
    Loan,
    Installment,
}

impl ForecastEventKind {
    /// 同日の並び順(予定収入を先に計上し、その後に支払いを引く)。
    const fn sort_rank(self) -> u8 {
        match self {
            Self::PlannedIncome => 0,
            Self::CardBilling => 1,
            Self::Loan => 2,
            Self::Installment => 3,
        }
    }

    fn to_payment_kind(self) -> Option<UpcomingPaymentKind> {
        match self {
            Self::PlannedIncome => None,
            Self::CardBilling => Some(UpcomingPaymentKind::CardBilling),
            Self::Loan => Some(UpcomingPaymentKind::Loan),
            Self::Installment => Some(UpcomingPaymentKind::Installment),
        }
    }
}

/// 残高推移の 1 イベント。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForecastEvent {
    /// 実際の発生日(支払日または入金予定日)。
    pub date: NaiveDate,
    /// 規定の支払日(銀行休業日ずれ表示用。予定収入では `None`)。
    pub scheduled_date: Option<NaiveDate>,
    pub kind: ForecastEventKind,
    /// 収入なら `income_id`、カード請求なら `card_id`、ローン・分割なら `loan_id`。
    pub source_id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    /// 増減額(収入は正、支払いは負)。
    pub delta: i64,
    /// このイベント後の見込み残高(現在残高が未登録のときは `None`)。
    pub projected_balance: Option<i64>,
    /// この支払いで見込み残高が 0 円を下回ったか。
    pub is_shortage: bool,
    pub installment_number: Option<u32>,
    pub payment_count: Option<u32>,
}

/// 残高が 0 円を下回る最初の支払いの情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceShortage {
    pub date: NaiveDate,
    pub payment_kind: UpcomingPaymentKind,
    pub source_id: i64,
    pub payment_name: String,
    pub card_id: Option<i64>,
    pub payment_amount: i64,
    /// 支払い後の残高(負の値)。
    pub balance_after: i64,
    /// 不足額(正の値)。
    pub shortage_amount: i64,
}

/// 引き落とし前の残高の見通し全体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceForecast {
    pub as_of: NaiveDate,
    pub horizon_days: i64,
    pub end_date: NaiveDate,
    pub bank_account_id: i64,
    pub bank_account_name: String,
    pub current_balance: Option<i64>,
    pub balance_on: Option<NaiveDate>,
    /// 基準日と残高日付の差(日数)。
    pub balance_age_days: Option<i64>,
    pub reliability: BalanceReliability,
    pub events: Vec<ForecastEvent>,
    /// 残高が 0 円を下回る最初の支払い(不足がない、または残高未登録時は `None`)。
    pub first_shortage: Option<BalanceShortage>,
    /// 期間中の最低見込み残高(現在残高が未登録のときは `None`)。
    pub lowest_balance: Option<i64>,
    /// 期間終了時点の見込み残高(現在残高が未登録のときは `None`)。
    pub ending_balance: Option<i64>,
}

#[derive(Debug, FromRow)]
struct PlannedIncomeRow {
    id: i64,
    received_on: String,
    amount: i64,
    source_name: String,
}

/// 口座残高の鮮度を判定する。
pub fn evaluate_balance_reliability(
    balance: Option<i64>,
    balance_on: Option<NaiveDate>,
    today: NaiveDate,
) -> (BalanceReliability, Option<i64>) {
    match (balance, balance_on) {
        (Some(_), Some(on)) => {
            let age_days = (today - on).num_days();
            if age_days >= STALE_BALANCE_DAYS {
                (BalanceReliability::Stale, Some(age_days))
            } else {
                (BalanceReliability::Fresh, Some(age_days))
            }
        }
        _ => (BalanceReliability::Missing, None),
    }
}

/// 基準日から指定日数(既定 60 日)の残高の見通しを計算する。
pub async fn get_balance_forecast(
    pool: &SqlitePool,
    today: NaiveDate,
    days: Option<i64>,
) -> Result<BalanceForecast> {
    let horizon_days = days.unwrap_or(DEFAULT_FORECAST_DAYS);
    if !(1..=MAX_FORECAST_DAYS).contains(&horizon_days) {
        return Err(KakeiboError::Validation(format!(
            "見通し期間は 1〜{MAX_FORECAST_DAYS} 日の範囲で指定してください。"
        )));
    }
    let end_date = today
        .checked_add_signed(Duration::days(horizon_days))
        .ok_or_else(|| {
            KakeiboError::Validation("見通し期間の計算範囲を超えています。".to_string())
        })?;

    let account = get_default_bank_account(pool).await?;
    let (reliability, balance_age_days) =
        evaluate_balance_reliability(account.last_balance, account.last_balance_on, today);

    // 残高の日付より後 かつ 今日以降(残高日付がない場合は今日以降)
    let min_event_date = match account.last_balance_on {
        Some(balance_on) => {
            let after_balance = balance_on.succ_opt().unwrap_or(balance_on);
            today.max(after_balance)
        }
        None => today,
    };

    let mut raw_events: Vec<ForecastEvent> = Vec::new();

    if min_event_date <= end_date {
        // 1. 今後の支払い(カード請求・ローン・分割)
        let payments = list_upcoming_payments(pool, today, Some(horizon_days)).await?;
        for item in payments {
            if item.actual_payment_on < min_event_date || item.actual_payment_on > end_date {
                continue;
            }
            if item.amount <= 0 {
                continue;
            }
            let kind = match item.kind {
                UpcomingPaymentKind::CardBilling => ForecastEventKind::CardBilling,
                UpcomingPaymentKind::Loan => ForecastEventKind::Loan,
                UpcomingPaymentKind::Installment => ForecastEventKind::Installment,
            };
            raw_events.push(ForecastEvent {
                date: item.actual_payment_on,
                scheduled_date: Some(item.scheduled_payment_on),
                kind,
                source_id: item.source_id,
                name: item.name,
                card_id: item.card_id,
                card_name: item.card_name,
                delta: -item.amount,
                projected_balance: None,
                is_shortage: false,
                installment_number: item.installment_number,
                payment_count: item.payment_count,
            });
        }

        // 2. 同じ期間の予定の収入(PLANNED)
        let planned_rows: Vec<PlannedIncomeRow> = sqlx::query_as(
            "SELECT id, received_on, amount, source_name \
             FROM incomes \
             WHERE status = ? \
               AND received_on >= ? AND received_on <= ? \
             ORDER BY received_on ASC, id ASC",
        )
        .bind(IncomeStatus::Planned.as_str())
        .bind(format_date(min_event_date))
        .bind(format_date(end_date))
        .fetch_all(pool)
        .await?;

        for row in planned_rows {
            let date = parse_date_db(&row.received_on)?;
            raw_events.push(ForecastEvent {
                date,
                scheduled_date: None,
                kind: ForecastEventKind::PlannedIncome,
                source_id: row.id,
                name: row.source_name,
                card_id: None,
                card_name: None,
                delta: row.amount,
                projected_balance: None,
                is_shortage: false,
                installment_number: None,
                payment_count: None,
            });
        }
    }

    raw_events.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| a.kind.sort_rank().cmp(&b.kind.sort_rank()))
            .then_with(|| a.source_id.cmp(&b.source_id))
            .then_with(|| a.installment_number.cmp(&b.installment_number))
    });

    let mut first_shortage: Option<BalanceShortage> = None;
    let (lowest_balance, ending_balance) = match account.last_balance {
        Some(start_balance) => {
            let mut running = start_balance;
            let mut lowest = start_balance;

            for ev in &mut raw_events {
                running += ev.delta;
                ev.projected_balance = Some(running);
                if running < lowest {
                    lowest = running;
                }
                if ev.delta < 0 && running < 0 {
                    ev.is_shortage = true;
                    if first_shortage.is_none() {
                        if let Some(payment_kind) = ev.kind.to_payment_kind() {
                            first_shortage = Some(BalanceShortage {
                                date: ev.date,
                                payment_kind,
                                source_id: ev.source_id,
                                payment_name: ev.name.clone(),
                                card_id: ev.card_id,
                                payment_amount: -ev.delta,
                                balance_after: running,
                                shortage_amount: -running,
                            });
                        }
                    }
                }
            }

            (Some(lowest), Some(running))
        }
        None => (None, None),
    };

    Ok(BalanceForecast {
        as_of: today,
        horizon_days,
        end_date,
        bank_account_id: account.id,
        bank_account_name: account.name,
        current_balance: account.last_balance,
        balance_on: account.last_balance_on,
        balance_age_days,
        reliability,
        events: raw_events,
        first_shortage,
        lowest_balance,
        ending_balance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, CreateManualExpenseInput, PaymentMethod};
    use crate::income::{
        create_recurring_income, ensure_planned_incomes_for_current_and_next_month,
        BusinessDayShiftRule, CreateRecurringIncomeInput,
    };
    use crate::loan::{create_loan, CreateLoanInput, LoanKind};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn set_default_balance(pool: &SqlitePool, balance: i64, balance_on: NaiveDate) {
        sqlx::query("UPDATE bank_accounts SET last_balance = ?, last_balance_on = ?")
            .bind(balance)
            .bind(format_date(balance_on))
            .execute(pool)
            .await
            .expect("残高更新");
    }

    async fn first_cat(pool: &SqlitePool, kind: CategoryKind) -> i64 {
        list_categories(pool, Some(kind), false)
            .await
            .expect("カテゴリ")[0]
            .id
    }

    #[tokio::test]
    async fn forecast_skips_payments_on_or_before_balance_date_and_adds_planned_income() {
        let pool = open_in_memory().await.expect("メモリDB");
        let exp_cat = first_cat(&pool, CategoryKind::Expense).await;
        let inc_cat = first_cat(&pool, CategoryKind::Income).await;

        // 基準日 2026-12-23、口座残高 30,000円 (2026-12-28 時点とみなすケースと 12-22 時点のケース)
        let rakuten = create_card(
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
                bank_withdrawal_keyword: Some("ラクテンカ-ド".to_string()),
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("楽天カード");

        // 11月利用 40,000円 -> 支払日 2026-12-28(月)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 15),
                amount: 40_000,
                shop_name: "11月買い物".to_string(),
                category_id: exp_cat,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("11月利用");

        // 12月利用 25,000円 -> 支払日 2027-01-27(水)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 10),
                amount: 25_000,
                shop_name: "12月買い物".to_string(),
                category_id: exp_cat,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("12月利用");

        // 給料(予定): 毎月25日 100,000円 -> 2026-12-25(金), 2027-01-25(月)
        create_recurring_income(
            &pool,
            CreateRecurringIncomeInput {
                name: "給料".to_string(),
                amount: 100_000,
                day_of_month: 25,
                category_id: inc_cat,
                match_keyword: Some("キュウヨ".to_string()),
                shift_rule: BusinessDayShiftRule::Before,
            },
        )
        .await
        .expect("定期収入");
        ensure_planned_incomes_for_current_and_next_month(&pool, ymd(2026, 12, 23))
            .await
            .expect("予定生成");

        // ケース1: 残高日付が 2026-12-28 の場合、12/25 給料と 12/28 支払いは残高日付以前なので含めない
        set_default_balance(&pool, 30_000, ymd(2026, 12, 28)).await;
        let fc1 = get_balance_forecast(&pool, ymd(2026, 12, 23), None)
            .await
            .expect("見通し1");
        assert_eq!(fc1.events.len(), 2); // 1/25 給料 + 1/27 楽天
        assert_eq!(fc1.events[0].date, ymd(2027, 1, 25));
        assert_eq!(fc1.events[0].delta, 100_000);
        assert_eq!(fc1.events[0].projected_balance, Some(130_000));
        assert_eq!(fc1.events[1].date, ymd(2027, 1, 27));
        assert_eq!(fc1.events[1].delta, -25_000);
        assert_eq!(fc1.events[1].projected_balance, Some(105_000));
        assert!(fc1.first_shortage.is_none());

        // ケース2: 残高日付が 2026-12-22 の場合、12/25 給料(+10万)のおかげで 12/28 支払い(-4万)も不足しない
        set_default_balance(&pool, 10_000, ymd(2026, 12, 22)).await;
        let fc2 = get_balance_forecast(&pool, ymd(2026, 12, 23), None)
            .await
            .expect("見通し2");
        assert_eq!(fc2.reliability, BalanceReliability::Fresh);
        assert_eq!(fc2.balance_age_days, Some(1));
        assert_eq!(fc2.events.len(), 4);
        assert_eq!(fc2.events[0].date, ymd(2026, 12, 25));
        assert_eq!(fc2.events[0].projected_balance, Some(110_000));
        assert_eq!(fc2.events[1].date, ymd(2026, 12, 28));
        assert_eq!(fc2.events[1].projected_balance, Some(70_000));
        assert!(fc2.first_shortage.is_none());
    }

    #[tokio::test]
    async fn detects_first_balance_shortage_and_stale_or_missing_balance() {
        let pool = open_in_memory().await.expect("メモリDB");

        // 残高未登録 -> Missing
        let missing = get_balance_forecast(&pool, ymd(2026, 12, 23), None)
            .await
            .expect("未登録見通し");
        assert_eq!(missing.reliability, BalanceReliability::Missing);
        assert_eq!(missing.current_balance, None);
        assert!(missing.first_shortage.is_none());

        // 13日前 -> Fresh、14日前 -> Stale
        set_default_balance(&pool, 20_000, ymd(2026, 12, 10)).await;
        let fresh = get_balance_forecast(&pool, ymd(2026, 12, 23), None)
            .await
            .expect("13日前");
        assert_eq!(fresh.reliability, BalanceReliability::Fresh);
        assert_eq!(fresh.balance_age_days, Some(13));

        set_default_balance(&pool, 20_000, ymd(2026, 12, 9)).await;
        let stale = get_balance_forecast(&pool, ymd(2026, 12, 23), None)
            .await
            .expect("14日前");
        assert_eq!(stale.reliability, BalanceReliability::Stale);
        assert_eq!(stale.balance_age_days, Some(14));

        // ローン返済: 2026-12-28 に 15,000円、2027-01-27 に 15,000円
        // 残高 20,000円 -> 12/28 後 5,000円 -> 1/27 後 -10,000円(10,000円不足)
        let loan = create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 45_000,
                monthly_amount: 15_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("ローン");

        let fc = get_balance_forecast(&pool, ymd(2026, 12, 23), Some(60))
            .await
            .expect("不足見通し");
        assert_eq!(fc.events.len(), 2);
        assert!(!fc.events[0].is_shortage);
        assert!(fc.events[1].is_shortage);

        let shortage = fc.first_shortage.expect("残高不足が検出されること");
        assert_eq!(shortage.date, ymd(2027, 1, 27));
        assert_eq!(shortage.payment_kind, UpcomingPaymentKind::Loan);
        assert_eq!(shortage.source_id, loan.id);
        assert_eq!(shortage.payment_name, "免許ローン");
        assert_eq!(shortage.payment_amount, 15_000);
        assert_eq!(shortage.balance_after, -10_000);
        assert_eq!(shortage.shortage_amount, 10_000);
        assert_eq!(fc.lowest_balance, Some(-10_000));
        assert_eq!(fc.ending_balance, Some(-10_000));
    }
}
