//! カード請求・今後の支払い予定・カードごとの残りの支払い集計。

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::billing::{
    billing_cycle_for_payment_month, billing_cycle_for_usage, billing_cycles_in_payment_range,
    calculate_loan_progress, generate_loan_schedule, next_billing_cycle, BillingCycle, YearMonth,
};
use crate::card::{get_card, list_cards, Card};
use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionStatus};
use crate::loan::{list_loan_records, LoanKind};
use crate::time::{format_date, parse_date_db};

/// 「今後の支払い」の既定の日数。
pub const DEFAULT_UPCOMING_DAYS: i64 = 90;
/// 「今後の支払い」で指定できる最大日数(約10年)。
pub const MAX_UPCOMING_DAYS: i64 = 3650;

/// カードごと・支払月ごとの請求集計結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardMonthlyBilling {
    pub card_id: i64,
    pub card_name: String,
    pub cycle: BillingCycle,
    /// `DISCARDED` と `NEEDS_REVIEW` を除いた請求合計額(円)。
    pub billed_amount: i64,
    /// `NEEDS_REVIEW`(要確認)の明細の合計額(円)。
    pub needs_review_amount: i64,
    /// 請求対象の明細件数。
    pub item_count: i64,
    /// `NEEDS_REVIEW` の明細件数。
    pub needs_review_count: i64,
}

/// 今後の支払い予定の種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UpcomingPaymentKind {
    CardBilling,
    Loan,
    Installment,
}

impl UpcomingPaymentKind {
    const fn sort_rank(self) -> u8 {
        match self {
            Self::CardBilling => 0,
            Self::Loan => 1,
            Self::Installment => 2,
        }
    }
}

/// 今後の支払い予定の 1 件(カード請求またはローン・分割の 1 回分)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpcomingPayment {
    pub kind: UpcomingPaymentKind,
    /// カード請求なら `card_id`、ローン・分割なら `loan_id`。
    pub source_id: i64,
    /// カード名またはローン・分割の名称。
    pub name: String,
    /// 紐づくカード ID(カード請求では自身の ID、ローンでは紐づくカード ID)。
    pub card_id: Option<i64>,
    /// 紐づくカード名。
    pub card_name: Option<String>,
    /// 規定の支払日(銀行休業日の調整前)。
    pub scheduled_payment_on: NaiveDate,
    /// 実際の支払日(銀行休業日の調整後)。
    pub actual_payment_on: NaiveDate,
    /// 支払額(円)。
    pub amount: i64,
    /// カード請求における `NEEDS_REVIEW` の額(ローンでは 0)。
    pub needs_review_amount: i64,
    /// ローン・分割の回数(何回目か)。カード請求では `None`。
    pub installment_number: Option<u32>,
    /// ローン・分割の総回数。カード請求では `None`。
    pub payment_count: Option<u32>,
}

/// カードごとの「残りの支払い」集計。
///
/// 基準日より後に支払日が来る請求の合計と、そのカードに紐づく有効なローン・分割の残額、
/// および最後の支払日を返す(解約予定カードで解約時期の目安に使う)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRemainingPayment {
    pub card_id: i64,
    /// 基準日より後に支払日が来るカード請求の合計(DISCARDED / NEEDS_REVIEW 除く)。
    pub remaining_billed_amount: i64,
    /// 基準日より後に支払日が来る `NEEDS_REVIEW` 明細の合計。
    pub remaining_needs_review_amount: i64,
    /// そのカードに紐づく有効なローン・分割の残額合計。
    pub remaining_loan_amount: i64,
    /// 残りの支払い合計(`remaining_billed_amount + remaining_loan_amount`)。
    pub total_remaining_amount: i64,
    /// 最後の支払日(残りの支払いがない場合は `None`)。
    pub last_payment_on: Option<NaiveDate>,
}

/// 「カード」画面の一覧表示向けサマリー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSummary {
    pub card: Card,
    pub next_billing: CardMonthlyBilling,
    pub remaining: CardRemainingPayment,
}

#[derive(Debug, FromRow)]
struct PeriodAggregateRow {
    billed_amount: i64,
    needs_review_amount: i64,
    item_count: i64,
    needs_review_count: i64,
}

#[derive(Debug, FromRow)]
struct CardTransactionSlimRow {
    used_on: String,
    amount: i64,
    status: String,
}

/// 指定カードの、指定した利用期間 `[period_start, period_end]` の集計を取得する。
async fn aggregate_card_period(
    pool: &SqlitePool,
    card_id: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> Result<PeriodAggregateRow> {
    let start_str = format_date(period_start);
    let end_str = format_date(period_end);

    let row: PeriodAggregateRow = sqlx::query_as(
        "SELECT \
            COALESCE(SUM(CASE WHEN status != ? THEN amount ELSE 0 END), 0) AS billed_amount, \
            COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) AS needs_review_amount, \
            COALESCE(SUM(CASE WHEN status != ? THEN 1 ELSE 0 END), 0) AS item_count, \
            COALESCE(SUM(CASE WHEN status = ? THEN 1 ELSE 0 END), 0) AS needs_review_count \
         FROM transactions \
         WHERE card_id = ? \
           AND payment_method = ? \
           AND used_on >= ? AND used_on <= ? \
           AND status != ?",
    )
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(card_id)
    .bind(PaymentMethod::Card.as_str())
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// カードと請求サイクルから `CardMonthlyBilling` を組み立てる。
async fn billing_for_card_cycle(
    pool: &SqlitePool,
    card: &Card,
    cycle: BillingCycle,
) -> Result<CardMonthlyBilling> {
    let agg = aggregate_card_period(pool, card.id, cycle.period_start, cycle.period_end).await?;
    Ok(CardMonthlyBilling {
        card_id: card.id,
        card_name: card.name.clone(),
        cycle,
        billed_amount: agg.billed_amount,
        needs_review_amount: agg.needs_review_amount,
        item_count: agg.item_count,
        needs_review_count: agg.needs_review_count,
    })
}

/// カードごと・支払月ごとの請求額を集計する。
pub async fn card_monthly_billing(
    pool: &SqlitePool,
    card_id: i64,
    payment_month: YearMonth,
) -> Result<CardMonthlyBilling> {
    let card = get_card(pool, card_id).await?;
    let cycle = billing_cycle_for_payment_month(payment_month, card.billing_rule())?;
    billing_for_card_cycle(pool, &card, cycle).await
}

/// 基準日から指定日数以内(既定 90 日、`as_of <= 支払日 <= as_of + days`)の支払いを、
/// カード請求とローン・分割返済をまとめて日付順で返す。
pub async fn list_upcoming_payments(
    pool: &SqlitePool,
    as_of: NaiveDate,
    days: Option<i64>,
) -> Result<Vec<UpcomingPayment>> {
    let span = days.unwrap_or(DEFAULT_UPCOMING_DAYS);
    if !(0..=MAX_UPCOMING_DAYS).contains(&span) {
        return Err(KakeiboError::Validation(format!(
            "対象日数は 0〜{MAX_UPCOMING_DAYS} 日の範囲で指定してください。"
        )));
    }
    let end_date = as_of
        .checked_add_signed(Duration::days(span))
        .ok_or_else(|| {
            KakeiboError::Validation("対象期間の計算範囲を超えています。".to_string())
        })?;

    let mut items = Vec::new();

    // 無効化したカードであっても、未引き落としの請求が残っている場合は予定に含める。
    let cards = list_cards(pool, true).await?;
    for card in &cards {
        let cycles = billing_cycles_in_payment_range(as_of, end_date, card.billing_rule())?;
        for cycle in cycles {
            let agg =
                aggregate_card_period(pool, card.id, cycle.period_start, cycle.period_end).await?;
            if agg.billed_amount > 0 || agg.needs_review_amount > 0 {
                items.push(UpcomingPayment {
                    kind: UpcomingPaymentKind::CardBilling,
                    source_id: card.id,
                    name: card.name.clone(),
                    card_id: Some(card.id),
                    card_name: Some(card.name.clone()),
                    scheduled_payment_on: cycle.scheduled_payment_on,
                    actual_payment_on: cycle.actual_payment_on,
                    amount: agg.billed_amount,
                    needs_review_amount: agg.needs_review_amount,
                    installment_number: None,
                    payment_count: None,
                });
            }
        }
    }

    // 有効なローン・分割払いの返済予定
    let loans = list_loan_records(pool, false).await?;
    for loan in &loans {
        let schedule = generate_loan_schedule(loan.schedule_rule())?;
        let kind = match loan.kind {
            LoanKind::Loan => UpcomingPaymentKind::Loan,
            LoanKind::Installment => UpcomingPaymentKind::Installment,
        };
        for inst in schedule {
            if inst.actual_payment_on >= as_of && inst.actual_payment_on <= end_date {
                items.push(UpcomingPayment {
                    kind,
                    source_id: loan.id,
                    name: loan.name.clone(),
                    card_id: loan.card_id,
                    card_name: loan.card_name.clone(),
                    scheduled_payment_on: inst.scheduled_payment_on,
                    actual_payment_on: inst.actual_payment_on,
                    amount: inst.amount,
                    needs_review_amount: 0,
                    installment_number: Some(inst.installment_number),
                    payment_count: Some(loan.payment_count),
                });
            }
        }
    }

    items.sort_by(|a, b| {
        a.actual_payment_on
            .cmp(&b.actual_payment_on)
            .then_with(|| a.scheduled_payment_on.cmp(&b.scheduled_payment_on))
            .then_with(|| a.kind.sort_rank().cmp(&b.kind.sort_rank()))
            .then_with(|| a.source_id.cmp(&b.source_id))
            .then_with(|| a.installment_number.cmp(&b.installment_number))
    });

    Ok(items)
}

/// カード単体の「残りの支払い」を計算する。
async fn compute_card_remaining(
    pool: &SqlitePool,
    card: &Card,
    as_of: NaiveDate,
    active_loans: &[crate::loan::Loan],
) -> Result<CardRemainingPayment> {
    let rule = card.billing_rule();
    // 基準日の前月の支払月より前の請求サイクルが、祝日調整を含めて基準日より後になることはない。
    let earliest_pm = YearMonth::from_date(as_of).add_months(-1)?;
    let earliest_cycle = billing_cycle_for_payment_month(earliest_pm, rule)?;
    let earliest_used_on = format_date(earliest_cycle.period_start);

    let rows: Vec<CardTransactionSlimRow> = sqlx::query_as(
        "SELECT used_on, amount, status \
         FROM transactions \
         WHERE card_id = ? \
           AND payment_method = ? \
           AND used_on >= ? \
           AND status != ?",
    )
    .bind(card.id)
    .bind(PaymentMethod::Card.as_str())
    .bind(&earliest_used_on)
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let mut remaining_billed_amount: i64 = 0;
    let mut remaining_needs_review_amount: i64 = 0;
    let mut last_payment_on: Option<NaiveDate> = None;

    for row in rows {
        let used_on = parse_date_db(&row.used_on)?;
        let cycle = billing_cycle_for_usage(used_on, rule)?;
        if cycle.actual_payment_on > as_of {
            if row.status == TransactionStatus::NeedsReview.as_str() {
                remaining_needs_review_amount += row.amount;
            } else {
                remaining_billed_amount += row.amount;
                last_payment_on = Some(match last_payment_on {
                    Some(prev) => prev.max(cycle.actual_payment_on),
                    None => cycle.actual_payment_on,
                });
            }
        }
    }

    let mut remaining_loan_amount: i64 = 0;
    for loan in active_loans {
        if loan.card_id != Some(card.id) {
            continue;
        }
        let progress = calculate_loan_progress(loan.schedule_rule(), as_of)?;
        if progress.remaining_amount > 0 {
            remaining_loan_amount += progress.remaining_amount;
            last_payment_on = Some(match last_payment_on {
                Some(prev) => prev.max(progress.final_payment_on),
                None => progress.final_payment_on,
            });
        }
    }

    Ok(CardRemainingPayment {
        card_id: card.id,
        remaining_billed_amount,
        remaining_needs_review_amount,
        remaining_loan_amount,
        total_remaining_amount: remaining_billed_amount + remaining_loan_amount,
        last_payment_on,
    })
}

/// 指定したカードの「残りの支払い」と最後の支払日を集計する。
pub async fn card_remaining_payment(
    pool: &SqlitePool,
    card_id: i64,
    as_of: NaiveDate,
) -> Result<CardRemainingPayment> {
    let card = get_card(pool, card_id).await?;
    let active_loans = list_loan_records(pool, false).await?;
    compute_card_remaining(pool, &card, as_of, &active_loans).await
}

/// カード一覧を、次回請求と残りの支払い情報つきで取得する。
pub async fn list_card_summaries(
    pool: &SqlitePool,
    include_inactive: bool,
    as_of: NaiveDate,
) -> Result<Vec<CardSummary>> {
    let cards = list_cards(pool, include_inactive).await?;
    let active_loans = list_loan_records(pool, false).await?;

    let mut summaries = Vec::with_capacity(cards.len());
    for card in cards {
        let next_cycle = next_billing_cycle(as_of, card.billing_rule())?;
        let next_billing = billing_for_card_cycle(pool, &card, next_cycle).await?;
        let remaining = compute_card_remaining(pool, &card, as_of, &active_loans).await?;
        summaries.push(CardSummary {
            card,
            next_billing,
            remaining,
        });
    }

    Ok(summaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, discard_expense, CreateManualExpenseInput};
    use crate::loan::{create_loan, set_loan_active, CreateLoanInput};
    use crate::time::{format_datetime, now_jst};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn first_expense_category_id(pool: &SqlitePool) -> i64 {
        list_categories(pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ取得")[0]
            .id
    }

    async fn insert_raw_card_tx(
        pool: &SqlitePool,
        used_on: NaiveDate,
        amount: i64,
        category_id: i64,
        card_id: i64,
        status: TransactionStatus,
    ) {
        let now = format_datetime(now_jst());
        sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES (?, ?, 'テスト店', 'テスト店', ?, 'CARD', ?, 'CSV', ?, NULL, ?, ?, NULL)",
        )
        .bind(format_date(used_on))
        .bind(amount)
        .bind(category_id)
        .bind(card_id)
        .bind(status.as_str())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("テスト明細挿入");
    }

    #[tokio::test]
    async fn aggregates_card_monthly_billing_excluding_discarded_and_separating_needs_review() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let cat_id = first_expense_category_id(&pool).await;

        // 楽天カード: 月末締め・翌月27日払い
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
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カード作成");

        // 2026年11月利用(2026年12月払い: 12/27日曜 -> 12/28月曜)
        // CONFIRMED: 3,000円
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 10),
                amount: 3_000,
                shop_name: "スーパー".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("確定明細");

        // PROVISIONAL: 2,000円(請求額に含める)
        insert_raw_card_tx(
            &pool,
            ymd(2026, 11, 20),
            2_000,
            cat_id,
            rakuten.id,
            TransactionStatus::Provisional,
        )
        .await;

        // NEEDS_REVIEW: 4,500円(別枠で返す)
        insert_raw_card_tx(
            &pool,
            ymd(2026, 11, 25),
            4_500,
            cat_id,
            rakuten.id,
            TransactionStatus::NeedsReview,
        )
        .await;

        // DISCARDED: 9,999円(除外)
        let to_discard = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 30),
                amount: 9_999,
                shop_name: "取り消し分".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("取り消し対象");
        discard_expense(&pool, to_discard.id)
            .await
            .expect("取り消し");

        // 翌月締め(12/1利用 -> 2027年1月払い)は 2026年12月請求に入らない
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 1),
                amount: 8_000,
                shop_name: "12月利用".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("12月利用");

        let billing = card_monthly_billing(
            &pool,
            rakuten.id,
            YearMonth {
                year: 2026,
                month: 12,
            },
        )
        .await
        .expect("12月請求集計");
        assert_eq!(billing.billed_amount, 5_000);
        assert_eq!(billing.item_count, 2);
        assert_eq!(billing.needs_review_amount, 4_500);
        assert_eq!(billing.needs_review_count, 1);
        assert_eq!(billing.cycle.scheduled_payment_on, ymd(2026, 12, 27));
        assert_eq!(billing.cycle.actual_payment_on, ymd(2026, 12, 28));
    }

    #[tokio::test]
    async fn lists_upcoming_payments_combining_cards_and_loans_sorted_by_date() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let cat_id = first_expense_category_id(&pool).await;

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
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("楽天作成");

        let jcb = create_card(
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
        .expect("JCB作成");

        // 楽天: 11月利用 -> 2026-12-28(月)払い 12,000円
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 15),
                amount: 12_000,
                shop_name: "楽天買い物".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("楽天明細");

        // JCB: 12/10利用(12/15締め) -> 2027-01-12(火・祝日ずれ)払い 7,500円
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 10),
                amount: 7_500,
                shop_name: "JCB買い物".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(jcb.id),
                memo: None,
            },
        )
        .await
        .expect("JCB明細");

        // オリコローン: 毎月27日 25,000円(2026-12-28, 2027-01-27, ...)
        create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 100_000,
                monthly_amount: 25_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 4,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("ローン作成");

        // 2026-12-22 から 30 日以内(2026-12-22〜2027-01-21)
        let upcoming_30 = list_upcoming_payments(&pool, ymd(2026, 12, 22), Some(30))
            .await
            .expect("30日以内取得");
        assert_eq!(upcoming_30.len(), 3);
        assert_eq!(upcoming_30[0].actual_payment_on, ymd(2026, 12, 28));
        assert_eq!(upcoming_30[0].kind, UpcomingPaymentKind::CardBilling);
        assert_eq!(upcoming_30[0].amount, 12_000);

        assert_eq!(upcoming_30[1].actual_payment_on, ymd(2026, 12, 28));
        assert_eq!(upcoming_30[1].kind, UpcomingPaymentKind::Loan);
        assert_eq!(upcoming_30[1].amount, 25_000);
        assert_eq!(upcoming_30[1].installment_number, Some(1));

        assert_eq!(upcoming_30[2].actual_payment_on, ymd(2027, 1, 12));
        assert_eq!(upcoming_30[2].kind, UpcomingPaymentKind::CardBilling);
        assert_eq!(upcoming_30[2].name, "JCBカード");
        assert_eq!(upcoming_30[2].amount, 7_500);

        // 既定90日以内(〜2027-03-22): 1/27, 3/1(2/27土の振替) も入る
        let upcoming_90 = list_upcoming_payments(&pool, ymd(2026, 12, 22), None)
            .await
            .expect("90日以内取得");
        assert_eq!(upcoming_90.len(), 5);
        assert_eq!(upcoming_90[3].actual_payment_on, ymd(2027, 1, 27));
        assert_eq!(upcoming_90[4].actual_payment_on, ymd(2027, 3, 1));
    }

    #[tokio::test]
    async fn calculates_card_remaining_payment_and_last_payment_date_for_cancel_planning() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let cat_id = first_expense_category_id(&pool).await;

        // 解約予定のペイディ(月末締め翌月27日)
        let paidy = create_card(
            &pool,
            CreateCardInput {
                name: "ペイディ".to_string(),
                issuer: CardIssuer::Paidy,
                kind: CardKind::Bnpl,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: true,
                memo: Some("払い終えたら解約".to_string()),
            },
        )
        .await
        .expect("ペイディ作成");

        // 2026-10 利用(支払日 11/27 -> 基準日 12/22 より前なので残りに含めない)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 15),
                amount: 10_000,
                shop_name: "支払い済み利用".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(paidy.id),
                memo: None,
            },
        )
        .await
        .expect("10月明細");

        // 2026-11 利用(支払日 12/28 -> 基準日 12/22 より後)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 20),
                amount: 6_000,
                shop_name: "11月利用".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(paidy.id),
                memo: None,
            },
        )
        .await
        .expect("11月明細");

        // 2026-12 利用(支払日 2027-01-27 -> 基準日 12/22 より後)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 5),
                amount: 4_000,
                shop_name: "12月利用".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(paidy.id),
                memo: None,
            },
        )
        .await
        .expect("12月明細");

        // ペイディの3回あと払い(有効): 2026-11-27(済), 2026-12-28(未), 2027-01-27(未)
        // さらに 2027-03-29(3/27土の振替) まで残る分割
        create_loan(
            &pool,
            CreateLoanInput {
                name: "イヤホン分割".to_string(),
                card_id: Some(paidy.id),
                kind: LoanKind::Installment,
                total_amount: 40_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 11, 27),
                payment_count: 4,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("分割作成");

        // 無効な分割は残りに含めない
        let inactive_loan = create_loan(
            &pool,
            CreateLoanInput {
                name: "無効分割".to_string(),
                card_id: Some(paidy.id),
                kind: LoanKind::Installment,
                total_amount: 90_000,
                monthly_amount: 30_000,
                first_payment_on: ymd(2027, 5, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("無効分割作成");
        set_loan_active(&pool, inactive_loan.id, false)
            .await
            .expect("無効化");

        let remaining = card_remaining_payment(&pool, paidy.id, ymd(2026, 12, 22))
            .await
            .expect("残り支払い取得");
        assert_eq!(remaining.remaining_billed_amount, 10_000); // 6,000 + 4,000
        assert_eq!(remaining.remaining_loan_amount, 30_000); // 4回のうち1回済、残り3回
        assert_eq!(remaining.total_remaining_amount, 40_000);
        // 4回目: 2027-02-27(土) -> 2027-03-01(月)
        assert_eq!(remaining.last_payment_on, Some(ymd(2027, 3, 1)));

        // サマリー一覧も整合していること
        let summaries = list_card_summaries(&pool, false, ymd(2026, 12, 22))
            .await
            .expect("サマリー取得");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].next_billing.billed_amount, 6_000);
        assert_eq!(
            summaries[0].next_billing.cycle.actual_payment_on,
            ymd(2026, 12, 28)
        );
        assert_eq!(summaries[0].remaining.total_remaining_amount, 40_000);

        // すべて払い終えた後の基準日(2027-03-01)では残り 0 円・最後の支払日 None
        let after_all = card_remaining_payment(&pool, paidy.id, ymd(2027, 3, 1))
            .await
            .expect("完済後取得");
        assert_eq!(after_all.total_remaining_amount, 0);
        assert_eq!(after_all.last_payment_on, None);
    }
}
