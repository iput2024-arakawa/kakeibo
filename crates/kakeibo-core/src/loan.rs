//! ローン・分割払いの管理と返済進捗の取得。

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::billing::{
    calculate_final_installment_amount, calculate_loan_progress, LoanProgress, LoanScheduleRule,
    MAX_PAYMENT_COUNT,
};
use crate::card::get_card;
use crate::error::{KakeiboError, Result};
use crate::time::{format_date, format_datetime, now_jst, parse_date_db, parse_datetime_db};

/// ローン・分割名の最大文字数。
pub const MAX_LOAN_NAME_LEN: usize = 100;
/// メモの最大文字数。
pub const MAX_LOAN_MEMO_LEN: usize = 500;
/// ローン総額・月額の上限(円)。
pub const MAX_LOAN_AMOUNT: i64 = 1_000_000_000;

/// ローン・分割払いの種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanKind {
    /// ローン(毎月の返済を支出として数える)。
    Loan,
    /// 分割払い(元の買い物がすでに支出に入っているため、毎月の返済は支出として数えない)。
    Installment,
}

impl LoanKind {
    /// DB 保存用の文字列表現を返す。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Loan => "LOAN",
            Self::Installment => "INSTALLMENT",
        }
    }

    /// 種別に応じた「支出として数える」の既定値を返す。
    pub const fn default_count_as_expense(self) -> bool {
        match self {
            Self::Loan => true,
            Self::Installment => false,
        }
    }

    /// ユーザー入力から `LoanKind` を解釈する。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "LOAN" => Ok(Self::Loan),
            "INSTALLMENT" => Ok(Self::Installment),
            _ => Err(KakeiboError::Validation(
                "種別はローン(LOAN)または分割払い(INSTALLMENT)を指定してください。".to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "LOAN" => Ok(Self::Loan),
            "INSTALLMENT" => Ok(Self::Installment),
            _ => Err(KakeiboError::DataIntegrity(
                "ローンの種別が不正です。".to_string(),
            )),
        }
    }
}

/// 登録済みローン・分割払い情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loan {
    pub id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub kind: LoanKind,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub final_amount: i64,
    pub first_payment_on: NaiveDate,
    pub payment_count: u32,
    pub payment_day: u32,
    pub count_as_expense: bool,
    pub is_active: bool,
    pub memo: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

impl Loan {
    /// 返済予定計算用のルールを返す。
    pub const fn schedule_rule(&self) -> LoanScheduleRule {
        LoanScheduleRule {
            total_amount: self.total_amount,
            monthly_amount: self.monthly_amount,
            first_payment_on: self.first_payment_on,
            payment_count: self.payment_count,
            payment_day: self.payment_day,
        }
    }
}

/// ローン・分割払いと基準日時点の返済進捗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanWithProgress {
    pub loan: Loan,
    pub progress: LoanProgress,
}

/// ローン・分割払いの追加時の入力。
#[derive(Debug, Clone)]
pub struct CreateLoanInput {
    pub name: String,
    pub card_id: Option<i64>,
    pub kind: LoanKind,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub first_payment_on: NaiveDate,
    pub payment_count: u32,
    pub payment_day: u32,
    /// `None` のときは種別の既定値(`LOAN=true`, `INSTALLMENT=false`)を使う。
    pub count_as_expense: Option<bool>,
    pub memo: Option<String>,
}

/// ローン・分割払いの編集時の入力。
#[derive(Debug, Clone)]
pub struct UpdateLoanInput {
    pub id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub kind: LoanKind,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub first_payment_on: NaiveDate,
    pub payment_count: u32,
    pub payment_day: u32,
    pub count_as_expense: Option<bool>,
    pub memo: Option<String>,
}

#[derive(Debug, FromRow)]
struct LoanRow {
    id: i64,
    name: String,
    card_id: Option<i64>,
    card_name: Option<String>,
    kind: String,
    total_amount: i64,
    monthly_amount: i64,
    first_payment_on: String,
    payment_count: i64,
    payment_day: i64,
    count_as_expense: i64,
    is_active: i64,
    memo: Option<String>,
    created_at: String,
    updated_at: String,
}

impl TryFrom<LoanRow> for Loan {
    type Error = KakeiboError;

    fn try_from(row: LoanRow) -> Result<Self> {
        let payment_count = u32::try_from(row.payment_count)
            .map_err(|_| KakeiboError::DataIntegrity("支払回数の値が不正です。".to_string()))?;
        let payment_day = u32::try_from(row.payment_day)
            .map_err(|_| KakeiboError::DataIntegrity("毎月の支払日の値が不正です。".to_string()))?;
        let final_amount =
            calculate_final_installment_amount(row.total_amount, row.monthly_amount, payment_count)
                .map_err(|_| {
                    KakeiboError::DataIntegrity("ローンの金額設定が不正です。".to_string())
                })?;

        Ok(Self {
            id: row.id,
            name: row.name,
            card_id: row.card_id,
            card_name: row.card_name,
            kind: LoanKind::parse_db(&row.kind)?,
            total_amount: row.total_amount,
            monthly_amount: row.monthly_amount,
            final_amount,
            first_payment_on: parse_date_db(&row.first_payment_on)?,
            payment_count,
            payment_day,
            count_as_expense: row.count_as_expense != 0,
            is_active: row.is_active != 0,
            memo: row.memo,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

struct ValidatedLoanFields {
    name: String,
    card_id: Option<i64>,
    total_amount: i64,
    monthly_amount: i64,
    payment_count: i64,
    payment_day: i64,
    count_as_expense: i64,
    memo: Option<String>,
}

#[allow(clippy::too_many_arguments)]
async fn validate_loan_fields(
    pool: &SqlitePool,
    name: &str,
    card_id: Option<i64>,
    existing_card_id: Option<i64>,
    kind: LoanKind,
    total_amount: i64,
    monthly_amount: i64,
    payment_count: u32,
    payment_day: u32,
    count_as_expense: Option<bool>,
    memo: Option<&str>,
) -> Result<ValidatedLoanFields> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err(KakeiboError::Validation(
            "ローン・分割の名称を入力してください。".to_string(),
        ));
    }
    if trimmed_name.chars().count() > MAX_LOAN_NAME_LEN {
        return Err(KakeiboError::Validation(format!(
            "名称は {MAX_LOAN_NAME_LEN} 文字以内で入力してください。"
        )));
    }

    if !(1..=MAX_LOAN_AMOUNT).contains(&total_amount) {
        return Err(KakeiboError::Validation(
            "支払総額は 1 円〜1,000,000,000 円の範囲で入力してください。".to_string(),
        ));
    }
    if !(1..=MAX_LOAN_AMOUNT).contains(&monthly_amount) {
        return Err(KakeiboError::Validation(
            "毎月の支払額は 1 円〜1,000,000,000 円の範囲で入力してください。".to_string(),
        ));
    }
    if !(1..=MAX_PAYMENT_COUNT).contains(&payment_count) {
        return Err(KakeiboError::Validation(format!(
            "支払回数は 1〜{MAX_PAYMENT_COUNT} 回の範囲で入力してください。"
        )));
    }
    if !(1..=31).contains(&payment_day) {
        return Err(KakeiboError::Validation(
            "毎月の支払日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
        ));
    }

    calculate_final_installment_amount(total_amount, monthly_amount, payment_count)?;

    if let Some(cid) = card_id {
        let card = match get_card(pool, cid).await {
            Ok(c) => c,
            Err(KakeiboError::NotFound(_)) => {
                return Err(KakeiboError::Validation(
                    "指定されたカードが見つかりません。".to_string(),
                ));
            }
            Err(err) => return Err(err),
        };
        // 新規指定(または別カードへの変更)では有効なカードに限る。
        if !card.is_active && existing_card_id != Some(cid) {
            return Err(KakeiboError::Validation(
                "無効なカードは指定できません。".to_string(),
            ));
        }
    }

    let normalized_memo = match memo {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_LOAN_MEMO_LEN {
                return Err(KakeiboError::Validation(format!(
                    "メモは {MAX_LOAN_MEMO_LEN} 文字以内で入力してください。"
                )));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let count_flag = count_as_expense.unwrap_or_else(|| kind.default_count_as_expense());

    Ok(ValidatedLoanFields {
        name: trimmed_name.to_string(),
        card_id,
        total_amount,
        monthly_amount,
        payment_count: i64::from(payment_count),
        payment_day: i64::from(payment_day),
        count_as_expense: if count_flag { 1 } else { 0 },
        memo: normalized_memo,
    })
}

const SELECT_LOAN_COLUMNS: &str = "SELECT \
    l.id, l.name, l.card_id, c.name AS card_name, l.kind, \
    l.total_amount, l.monthly_amount, l.first_payment_on, \
    l.payment_count, l.payment_day, l.count_as_expense, l.is_active, \
    l.memo, l.created_at, l.updated_at \
FROM loans l \
LEFT JOIN cards c ON c.id = l.card_id";

/// ID でローン・分割払いを 1 件取得する。
pub async fn get_loan(pool: &SqlitePool, id: i64) -> Result<Loan> {
    let query = format!("{SELECT_LOAN_COLUMNS} WHERE l.id = ?");
    let row: Option<LoanRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定されたローン・分割払いが見つかりません。".to_string())
    })?;
    Loan::try_from(row)
}

/// ローン・分割払いの一覧(生データ)を取得する。
pub async fn list_loan_records(pool: &SqlitePool, include_inactive: bool) -> Result<Vec<Loan>> {
    let query = if include_inactive {
        format!("{SELECT_LOAN_COLUMNS} ORDER BY l.is_active DESC, l.id ASC")
    } else {
        format!("{SELECT_LOAN_COLUMNS} WHERE l.is_active = 1 ORDER BY l.id ASC")
    };
    let rows: Vec<LoanRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(Loan::try_from).collect()
}

/// ローン・分割払いの一覧を返済の進み具合つきで取得する。
pub async fn list_loans(
    pool: &SqlitePool,
    include_inactive: bool,
    as_of: NaiveDate,
) -> Result<Vec<LoanWithProgress>> {
    let loans = list_loan_records(pool, include_inactive).await?;
    let mut results = Vec::with_capacity(loans.len());
    for loan in loans {
        let progress = calculate_loan_progress(loan.schedule_rule(), as_of)?;
        results.push(LoanWithProgress { loan, progress });
    }
    Ok(results)
}

/// 新しいローン・分割払いを登録する。
pub async fn create_loan(pool: &SqlitePool, input: CreateLoanInput) -> Result<Loan> {
    let validated = validate_loan_fields(
        pool,
        &input.name,
        input.card_id,
        None,
        input.kind,
        input.total_amount,
        input.monthly_amount,
        input.payment_count,
        input.payment_day,
        input.count_as_expense,
        input.memo.as_deref(),
    )
    .await?;

    let first_payment_on = format_date(input.first_payment_on);
    let now = format_datetime(now_jst());

    let result = sqlx::query(
        "INSERT INTO loans (\
            name, card_id, kind, total_amount, monthly_amount, first_payment_on, \
            payment_count, payment_day, count_as_expense, is_active, memo, created_at, updated_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(&validated.name)
    .bind(validated.card_id)
    .bind(input.kind.as_str())
    .bind(validated.total_amount)
    .bind(validated.monthly_amount)
    .bind(&first_payment_on)
    .bind(validated.payment_count)
    .bind(validated.payment_day)
    .bind(validated.count_as_expense)
    .bind(&validated.memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_loan(pool, result.last_insert_rowid()).await
}

/// ローン・分割払いの内容を更新する。
pub async fn update_loan(pool: &SqlitePool, input: UpdateLoanInput) -> Result<Loan> {
    let existing = get_loan(pool, input.id).await?;
    let validated = validate_loan_fields(
        pool,
        &input.name,
        input.card_id,
        existing.card_id,
        input.kind,
        input.total_amount,
        input.monthly_amount,
        input.payment_count,
        input.payment_day,
        input.count_as_expense,
        input.memo.as_deref(),
    )
    .await?;

    let first_payment_on = format_date(input.first_payment_on);
    let now = format_datetime(now_jst());

    sqlx::query(
        "UPDATE loans \
         SET name = ?, card_id = ?, kind = ?, total_amount = ?, monthly_amount = ?, \
             first_payment_on = ?, payment_count = ?, payment_day = ?, \
             count_as_expense = ?, memo = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&validated.name)
    .bind(validated.card_id)
    .bind(input.kind.as_str())
    .bind(validated.total_amount)
    .bind(validated.monthly_amount)
    .bind(&first_payment_on)
    .bind(validated.payment_count)
    .bind(validated.payment_day)
    .bind(validated.count_as_expense)
    .bind(&validated.memo)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_loan(pool, input.id).await
}

/// ローン・分割払いの有効/無効を切り替える。
pub async fn set_loan_active(pool: &SqlitePool, id: i64, is_active: bool) -> Result<Loan> {
    let _existing = get_loan(pool, id).await?;
    let now = format_datetime(now_jst());
    let flag: i64 = if is_active { 1 } else { 0 };

    sqlx::query("UPDATE loans SET is_active = ?, updated_at = ? WHERE id = ?")
        .bind(flag)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;

    get_loan(pool, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, set_card_active, CardIssuer, CardKind, CreateCardInput};
    use crate::db::open_in_memory;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[tokio::test]
    async fn creates_updates_lists_and_toggles_loans_with_progress() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let orico = create_card(
            &pool,
            CreateCardInput {
                name: "オリコ".to_string(),
                issuer: CardIssuer::Orico,
                kind: CardKind::Loan,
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
        .expect("オリコ作成");

        let loan = create_loan(
            &pool,
            CreateLoanInput {
                name: "  運転免許ローン  ".to_string(),
                card_id: Some(orico.id),
                kind: LoanKind::Loan,
                total_amount: 300_000,
                monthly_amount: 25_000,
                first_payment_on: ymd(2026, 10, 27),
                payment_count: 12,
                payment_day: 27,
                count_as_expense: None,
                memo: Some(" 教習所費用 ".to_string()),
            },
        )
        .await
        .expect("ローン作成");

        assert_eq!(loan.name, "運転免許ローン");
        assert_eq!(loan.card_id, Some(orico.id));
        assert_eq!(loan.card_name.as_deref(), Some("オリコ"));
        assert_eq!(loan.final_amount, 25_000);
        assert!(loan.count_as_expense);
        assert!(loan.is_active);
        assert_eq!(loan.memo.as_deref(), Some("教習所費用"));

        // 2026-12-22 時点: 10/27, 11/27 の 2 回が支払済み(12/27 は 12/28 払いなので未払い)
        let items = list_loans(&pool, false, ymd(2026, 12, 22))
            .await
            .expect("一覧取得");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].progress.paid_count, 2);
        assert_eq!(items[0].progress.remaining_count, 10);
        assert_eq!(items[0].progress.paid_amount, 50_000);
        assert_eq!(items[0].progress.remaining_amount, 250_000);
        assert_eq!(
            items[0]
                .progress
                .next_payment
                .expect("次回あり")
                .actual_payment_on,
            ymd(2026, 12, 28)
        );

        // 分割払いへの更新(count_as_expense の既定は false)
        let updated = update_loan(
            &pool,
            UpdateLoanInput {
                id: loan.id,
                name: "PC 3回払い".to_string(),
                card_id: None,
                kind: LoanKind::Installment,
                total_amount: 100_000,
                monthly_amount: 33_300,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("ローン更新");
        assert_eq!(updated.kind, LoanKind::Installment);
        assert_eq!(updated.card_id, None);
        assert_eq!(updated.card_name, None);
        assert_eq!(updated.final_amount, 33_400);
        assert!(!updated.count_as_expense);

        // 無効化とフィルタ
        let disabled = set_loan_active(&pool, loan.id, false)
            .await
            .expect("無効化");
        assert!(!disabled.is_active);
        assert!(list_loans(&pool, false, ymd(2026, 12, 22))
            .await
            .expect("有効のみ")
            .is_empty());
        assert_eq!(
            list_loans(&pool, true, ymd(2026, 12, 22))
                .await
                .expect("無効含む")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn validates_loan_amounts_and_card_reference() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        // 最終回が 0 円以下
        let err = create_loan(
            &pool,
            CreateLoanInput {
                name: "不正ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 20_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect_err("最終回0円はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        // 存在しないカード
        let missing_card = create_loan(
            &pool,
            CreateLoanInput {
                name: "不明カードローン".to_string(),
                card_id: Some(9999),
                kind: LoanKind::Installment,
                total_amount: 30_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect_err("存在しないカードはエラー");
        assert!(matches!(missing_card, KakeiboError::Validation(_)));

        // 無効カードは新規指定不可
        let card = create_card(
            &pool,
            CreateCardInput {
                name: "解約済みカード".to_string(),
                issuer: CardIssuer::Paidy,
                kind: CardKind::Bnpl,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: true,
                memo: None,
            },
        )
        .await
        .expect("カード作成");
        set_card_active(&pool, card.id, false)
            .await
            .expect("無効化");

        let inactive_card = create_loan(
            &pool,
            CreateLoanInput {
                name: "無効カード分割".to_string(),
                card_id: Some(card.id),
                kind: LoanKind::Installment,
                total_amount: 30_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect_err("無効カードはエラー");
        assert!(matches!(inactive_card, KakeiboError::Validation(_)));
    }
}
