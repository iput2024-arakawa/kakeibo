//! カード・あと払い・ローン会社の管理と初期値プリセット。

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::billing::{BillingRule, END_OF_MONTH_DAY};
use crate::error::{KakeiboError, Result};
use crate::time::{format_date, format_datetime, now_jst, parse_date_db, parse_datetime_db};

/// カード名の最大文字数。
pub const MAX_CARD_NAME_LEN: usize = 100;
/// 引き落とし照合キーワードの最大文字数。
pub const MAX_BANK_WITHDRAWAL_KEYWORD_LEN: usize = 100;
/// メモの最大文字数。
pub const MAX_CARD_MEMO_LEN: usize = 500;

/// カード会社・サービスの発行元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CardIssuer {
    Rakuten,
    AmazonMastercard,
    Jcb,
    Paidy,
    Orico,
    Other,
}

impl CardIssuer {
    /// DB 保存用の文字列表現を返す。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rakuten => "RAKUTEN",
            Self::AmazonMastercard => "AMAZON_MASTERCARD",
            Self::Jcb => "JCB",
            Self::Paidy => "PAIDY",
            Self::Orico => "ORICO",
            Self::Other => "OTHER",
        }
    }

    /// ユーザー入力から `CardIssuer` を解釈する。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "RAKUTEN" => Ok(Self::Rakuten),
            "AMAZON_MASTERCARD" => Ok(Self::AmazonMastercard),
            "JCB" => Ok(Self::Jcb),
            "PAIDY" => Ok(Self::Paidy),
            "ORICO" => Ok(Self::Orico),
            "OTHER" => Ok(Self::Other),
            _ => Err(KakeiboError::Validation(
                "カード会社の指定が正しくありません。".to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "RAKUTEN" => Ok(Self::Rakuten),
            "AMAZON_MASTERCARD" => Ok(Self::AmazonMastercard),
            "JCB" => Ok(Self::Jcb),
            "PAIDY" => Ok(Self::Paidy),
            "ORICO" => Ok(Self::Orico),
            "OTHER" => Ok(Self::Other),
            _ => Err(KakeiboError::DataIntegrity(
                "カード会社の値が不正です。".to_string(),
            )),
        }
    }
}

/// カードの種類(クレジット / あと払い / ローン)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CardKind {
    Credit,
    Bnpl,
    Loan,
}

impl CardKind {
    /// DB 保存用の文字列表現を返す。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Credit => "CREDIT",
            Self::Bnpl => "BNPL",
            Self::Loan => "LOAN",
        }
    }

    /// ユーザー入力から `CardKind` を解釈する。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "CREDIT" => Ok(Self::Credit),
            "BNPL" => Ok(Self::Bnpl),
            "LOAN" => Ok(Self::Loan),
            _ => Err(KakeiboError::Validation(
                "カードの種類はクレジット(CREDIT)・あと払い(BNPL)・ローン(LOAN)から指定してください。"
                    .to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "CREDIT" => Ok(Self::Credit),
            "BNPL" => Ok(Self::Bnpl),
            "LOAN" => Ok(Self::Loan),
            _ => Err(KakeiboError::DataIntegrity(
                "カードの種類の値が不正です。".to_string(),
            )),
        }
    }
}

/// カード会社ごとの初期値プリセット。
///
/// 登録フォームの初期値として使い、利用者が実際の会員ページに合わせて変更できる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPreset {
    pub issuer: CardIssuer,
    pub default_name: &'static str,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    /// ゆうちょ銀行の出金内容に含まれる文字の初期候補(実物未確認)。
    pub default_bank_withdrawal_keyword: Option<&'static str>,
}

/// 指定したカード会社の初期値プリセットを返す。
pub const fn card_preset(issuer: CardIssuer) -> CardPreset {
    match issuer {
        CardIssuer::Rakuten => CardPreset {
            issuer,
            default_name: "楽天カード",
            kind: CardKind::Credit,
            closing_day: END_OF_MONTH_DAY,
            payment_day: 27,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: Some("ラクテンカ-ド"),
        },
        CardIssuer::AmazonMastercard => CardPreset {
            issuer,
            default_name: "Amazon Mastercard",
            kind: CardKind::Credit,
            closing_day: END_OF_MONTH_DAY,
            payment_day: 26,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: Some("ミツイスミトモカ-ド"),
        },
        CardIssuer::Jcb => CardPreset {
            issuer,
            default_name: "JCBカード",
            kind: CardKind::Credit,
            closing_day: 15,
            payment_day: 10,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: Some("ジエ-シ-ビ-"),
        },
        CardIssuer::Paidy => CardPreset {
            issuer,
            default_name: "ペイディ",
            kind: CardKind::Bnpl,
            closing_day: END_OF_MONTH_DAY,
            payment_day: 27,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: Some("ペイデイ"),
        },
        CardIssuer::Orico => CardPreset {
            issuer,
            default_name: "オリコ",
            kind: CardKind::Loan,
            closing_day: END_OF_MONTH_DAY,
            payment_day: 27,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: Some("オリコ"),
        },
        CardIssuer::Other => CardPreset {
            issuer,
            default_name: "",
            kind: CardKind::Credit,
            closing_day: END_OF_MONTH_DAY,
            payment_day: 27,
            payment_month_offset: 1,
            default_bank_withdrawal_keyword: None,
        },
    }
}

/// 全カード会社の初期値プリセット一覧を返す。
pub fn list_card_presets() -> Vec<CardPreset> {
    vec![
        card_preset(CardIssuer::Rakuten),
        card_preset(CardIssuer::AmazonMastercard),
        card_preset(CardIssuer::Jcb),
        card_preset(CardIssuer::Paidy),
        card_preset(CardIssuer::Orico),
        card_preset(CardIssuer::Other),
    ]
}

/// 登録済みカード情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: i64,
    pub name: String,
    pub issuer: CardIssuer,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub email_tracking_since: Option<NaiveDate>,
    pub bank_withdrawal_keyword: Option<String>,
    pub is_active: bool,
    pub planned_cancel: bool,
    pub memo: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

impl Card {
    /// このカードの締め日・支払日ルールを返す。
    pub const fn billing_rule(&self) -> BillingRule {
        BillingRule {
            closing_day: self.closing_day,
            payment_day: self.payment_day,
            payment_month_offset: self.payment_month_offset,
        }
    }
}

/// カード追加時の入力。
#[derive(Debug, Clone)]
pub struct CreateCardInput {
    pub name: String,
    pub issuer: CardIssuer,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub email_tracking_since: Option<NaiveDate>,
    pub bank_withdrawal_keyword: Option<String>,
    pub planned_cancel: bool,
    pub memo: Option<String>,
}

/// カード編集時の入力。
#[derive(Debug, Clone)]
pub struct UpdateCardInput {
    pub id: i64,
    pub name: String,
    pub issuer: CardIssuer,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub email_tracking_since: Option<NaiveDate>,
    pub bank_withdrawal_keyword: Option<String>,
    pub planned_cancel: bool,
    pub memo: Option<String>,
}

#[derive(Debug, FromRow)]
struct CardRow {
    id: i64,
    name: String,
    issuer: String,
    kind: String,
    closing_day: i64,
    payment_day: i64,
    payment_month_offset: i64,
    last4: Option<String>,
    email_tracking_since: Option<String>,
    bank_withdrawal_keyword: Option<String>,
    is_active: i64,
    planned_cancel: i64,
    memo: Option<String>,
    created_at: String,
    updated_at: String,
}

impl TryFrom<CardRow> for Card {
    type Error = KakeiboError;

    fn try_from(row: CardRow) -> Result<Self> {
        let closing_day = u32::try_from(row.closing_day)
            .map_err(|_| KakeiboError::DataIntegrity("締め日の値が不正です。".to_string()))?;
        let payment_day = u32::try_from(row.payment_day)
            .map_err(|_| KakeiboError::DataIntegrity("支払日の値が不正です。".to_string()))?;
        let payment_month_offset = u32::try_from(row.payment_month_offset).map_err(|_| {
            KakeiboError::DataIntegrity("支払月オフセットの値が不正です。".to_string())
        })?;
        let email_tracking_since = match row.email_tracking_since {
            Some(raw) => Some(parse_date_db(&raw)?),
            None => None,
        };

        Ok(Self {
            id: row.id,
            name: row.name,
            issuer: CardIssuer::parse_db(&row.issuer)?,
            kind: CardKind::parse_db(&row.kind)?,
            closing_day,
            payment_day,
            payment_month_offset,
            last4: row.last4,
            email_tracking_since,
            bank_withdrawal_keyword: row.bank_withdrawal_keyword,
            is_active: row.is_active != 0,
            planned_cancel: row.planned_cancel != 0,
            memo: row.memo,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

struct ValidatedCardFields {
    name: String,
    closing_day: i64,
    payment_day: i64,
    payment_month_offset: i64,
    last4: Option<String>,
    bank_withdrawal_keyword: Option<String>,
    memo: Option<String>,
}

fn validate_card_fields(
    name: &str,
    closing_day: u32,
    payment_day: u32,
    payment_month_offset: u32,
    last4: Option<&str>,
    bank_withdrawal_keyword: Option<&str>,
    memo: Option<&str>,
) -> Result<ValidatedCardFields> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err(KakeiboError::Validation(
            "カード名を入力してください。".to_string(),
        ));
    }
    if trimmed_name.chars().count() > MAX_CARD_NAME_LEN {
        return Err(KakeiboError::Validation(format!(
            "カード名は {MAX_CARD_NAME_LEN} 文字以内で入力してください。"
        )));
    }

    BillingRule {
        closing_day,
        payment_day,
        payment_month_offset,
    }
    .validate()?;

    let normalized_last4 = match last4 {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() == 4 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                Some(trimmed.to_string())
            } else {
                return Err(KakeiboError::Validation(
                    "カード下4桁は半角数字4桁で入力してください。".to_string(),
                ));
            }
        }
        None => None,
    };

    let normalized_keyword = match bank_withdrawal_keyword {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_BANK_WITHDRAWAL_KEYWORD_LEN {
                return Err(KakeiboError::Validation(format!(
                    "引き落とし確認キーワードは {MAX_BANK_WITHDRAWAL_KEYWORD_LEN} 文字以内で入力してください。"
                )));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let normalized_memo = match memo {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_CARD_MEMO_LEN {
                return Err(KakeiboError::Validation(format!(
                    "メモは {MAX_CARD_MEMO_LEN} 文字以内で入力してください。"
                )));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    Ok(ValidatedCardFields {
        name: trimmed_name.to_string(),
        closing_day: i64::from(closing_day),
        payment_day: i64::from(payment_day),
        payment_month_offset: i64::from(payment_month_offset),
        last4: normalized_last4,
        bank_withdrawal_keyword: normalized_keyword,
        memo: normalized_memo,
    })
}

const SELECT_CARD_COLUMNS: &str = "SELECT \
    id, name, issuer, kind, closing_day, payment_day, payment_month_offset, \
    last4, email_tracking_since, bank_withdrawal_keyword, is_active, planned_cancel, \
    memo, created_at, updated_at \
FROM cards";

/// ID でカードを 1 件取得する。
pub async fn get_card(pool: &SqlitePool, id: i64) -> Result<Card> {
    let query = format!("{SELECT_CARD_COLUMNS} WHERE id = ?");
    let row: Option<CardRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row = row
        .ok_or_else(|| KakeiboError::NotFound("指定されたカードが見つかりません。".to_string()))?;
    Card::try_from(row)
}

/// カード一覧を取得する(有効なものを先頭に、ID 昇順)。
pub async fn list_cards(pool: &SqlitePool, include_inactive: bool) -> Result<Vec<Card>> {
    let query = if include_inactive {
        format!("{SELECT_CARD_COLUMNS} ORDER BY is_active DESC, id ASC")
    } else {
        format!("{SELECT_CARD_COLUMNS} WHERE is_active = 1 ORDER BY id ASC")
    };
    let rows: Vec<CardRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(Card::try_from).collect()
}

/// 新しいカードを登録する。
pub async fn create_card(pool: &SqlitePool, input: CreateCardInput) -> Result<Card> {
    let validated = validate_card_fields(
        &input.name,
        input.closing_day,
        input.payment_day,
        input.payment_month_offset,
        input.last4.as_deref(),
        input.bank_withdrawal_keyword.as_deref(),
        input.memo.as_deref(),
    )?;

    let now = format_datetime(now_jst());
    let planned_cancel: i64 = if input.planned_cancel { 1 } else { 0 };
    let email_tracking_since = input.email_tracking_since.map(format_date);

    let result = sqlx::query(
        "INSERT INTO cards (\
            name, issuer, kind, closing_day, payment_day, payment_month_offset, \
            last4, email_tracking_since, bank_withdrawal_keyword, is_active, planned_cancel, \
            memo, created_at, updated_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?, ?)",
    )
    .bind(&validated.name)
    .bind(input.issuer.as_str())
    .bind(input.kind.as_str())
    .bind(validated.closing_day)
    .bind(validated.payment_day)
    .bind(validated.payment_month_offset)
    .bind(&validated.last4)
    .bind(&email_tracking_since)
    .bind(&validated.bank_withdrawal_keyword)
    .bind(planned_cancel)
    .bind(&validated.memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_card(pool, result.last_insert_rowid()).await
}

/// 登録済みカードの設定を更新する。
pub async fn update_card(pool: &SqlitePool, input: UpdateCardInput) -> Result<Card> {
    let _existing = get_card(pool, input.id).await?;
    let validated = validate_card_fields(
        &input.name,
        input.closing_day,
        input.payment_day,
        input.payment_month_offset,
        input.last4.as_deref(),
        input.bank_withdrawal_keyword.as_deref(),
        input.memo.as_deref(),
    )?;

    let now = format_datetime(now_jst());
    let planned_cancel: i64 = if input.planned_cancel { 1 } else { 0 };
    let email_tracking_since = input.email_tracking_since.map(format_date);

    sqlx::query(
        "UPDATE cards \
         SET name = ?, issuer = ?, kind = ?, closing_day = ?, payment_day = ?, \
             payment_month_offset = ?, last4 = ?, email_tracking_since = ?, \
             bank_withdrawal_keyword = ?, planned_cancel = ?, memo = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&validated.name)
    .bind(input.issuer.as_str())
    .bind(input.kind.as_str())
    .bind(validated.closing_day)
    .bind(validated.payment_day)
    .bind(validated.payment_month_offset)
    .bind(&validated.last4)
    .bind(&email_tracking_since)
    .bind(&validated.bank_withdrawal_keyword)
    .bind(planned_cancel)
    .bind(&validated.memo)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_card(pool, input.id).await
}

/// カードの有効/無効を切り替える。
pub async fn set_card_active(pool: &SqlitePool, id: i64, is_active: bool) -> Result<Card> {
    let _existing = get_card(pool, id).await?;
    let now = format_datetime(now_jst());
    let flag: i64 = if is_active { 1 } else { 0 };

    sqlx::query("UPDATE cards SET is_active = ?, updated_at = ? WHERE id = ?")
        .bind(flag)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;

    get_card(pool, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn card_presets_match_issuer_defaults() {
        let rakuten = card_preset(CardIssuer::Rakuten);
        assert_eq!(rakuten.kind, CardKind::Credit);
        assert_eq!(rakuten.closing_day, 31);
        assert_eq!(rakuten.payment_day, 27);
        assert_eq!(rakuten.payment_month_offset, 1);
        assert_eq!(
            rakuten.default_bank_withdrawal_keyword,
            Some("ラクテンカ-ド")
        );

        let amazon = card_preset(CardIssuer::AmazonMastercard);
        assert_eq!(amazon.kind, CardKind::Credit);
        assert_eq!(amazon.closing_day, 31);
        assert_eq!(amazon.payment_day, 26);
        assert_eq!(amazon.payment_month_offset, 1);
        assert_eq!(
            amazon.default_bank_withdrawal_keyword,
            Some("ミツイスミトモカ-ド")
        );

        let jcb = card_preset(CardIssuer::Jcb);
        assert_eq!(jcb.kind, CardKind::Credit);
        assert_eq!(jcb.closing_day, 15);
        assert_eq!(jcb.payment_day, 10);
        assert_eq!(jcb.payment_month_offset, 1);
        assert_eq!(jcb.default_bank_withdrawal_keyword, Some("ジエ-シ-ビ-"));

        let paidy = card_preset(CardIssuer::Paidy);
        assert_eq!(paidy.kind, CardKind::Bnpl);
        assert_eq!(paidy.closing_day, 31);
        assert_eq!(paidy.payment_day, 27);
        assert_eq!(paidy.payment_month_offset, 1);
        assert_eq!(paidy.default_bank_withdrawal_keyword, Some("ペイデイ"));

        let orico = card_preset(CardIssuer::Orico);
        assert_eq!(orico.kind, CardKind::Loan);
        assert_eq!(orico.default_bank_withdrawal_keyword, Some("オリコ"));

        assert_eq!(
            card_preset(CardIssuer::Other).default_bank_withdrawal_keyword,
            None
        );

        assert_eq!(list_card_presets().len(), 6);
    }

    #[tokio::test]
    async fn creates_updates_and_toggles_card_active() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let created = create_card(
            &pool,
            CreateCardInput {
                name: "  楽天カード  ".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: Some("1234".to_string()),
                email_tracking_since: Some(
                    NaiveDate::from_ymd_opt(2026, 12, 1).expect("有効な日付"),
                ),
                bank_withdrawal_keyword: Some("  ラクテンカ-ド  ".to_string()),
                planned_cancel: false,
                memo: Some(" メインカード ".to_string()),
            },
        )
        .await
        .expect("カードを追加できること");

        assert_eq!(created.name, "楽天カード");
        assert_eq!(created.issuer, CardIssuer::Rakuten);
        assert_eq!(created.kind, CardKind::Credit);
        assert_eq!(created.closing_day, 31);
        assert_eq!(created.payment_day, 27);
        assert_eq!(created.payment_month_offset, 1);
        assert_eq!(created.last4.as_deref(), Some("1234"));
        assert_eq!(
            created.email_tracking_since,
            Some(NaiveDate::from_ymd_opt(2026, 12, 1).expect("有効な日付"))
        );
        assert_eq!(
            created.bank_withdrawal_keyword.as_deref(),
            Some("ラクテンカ-ド")
        );
        assert!(created.is_active);
        assert!(!created.planned_cancel);
        assert_eq!(created.memo.as_deref(), Some("メインカード"));

        let updated = update_card(
            &pool,
            UpdateCardInput {
                id: created.id,
                name: "Amazon Mastercard".to_string(),
                issuer: CardIssuer::AmazonMastercard,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 26,
                payment_month_offset: 1,
                last4: Some("   ".to_string()),
                email_tracking_since: None,
                bank_withdrawal_keyword: Some("   ".to_string()),
                planned_cancel: true,
                memo: None,
            },
        )
        .await
        .expect("カードを更新できること");

        assert_eq!(updated.name, "Amazon Mastercard");
        assert_eq!(updated.issuer, CardIssuer::AmazonMastercard);
        assert_eq!(updated.payment_day, 26);
        assert_eq!(updated.last4, None);
        assert_eq!(updated.email_tracking_since, None);
        assert_eq!(updated.bank_withdrawal_keyword, None);
        assert!(updated.planned_cancel);
        assert_eq!(updated.memo, None);

        let disabled = set_card_active(&pool, created.id, false)
            .await
            .expect("無効化できること");
        assert!(!disabled.is_active);

        let active_only = list_cards(&pool, false).await.expect("有効のみ取得");
        assert!(active_only.is_empty());

        let with_inactive = list_cards(&pool, true).await.expect("無効含めて取得");
        assert_eq!(with_inactive.len(), 1);
        assert!(!with_inactive[0].is_active);
    }

    #[tokio::test]
    async fn validates_card_inputs() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        // 空のカード名
        let err = create_card(
            &pool,
            CreateCardInput {
                name: "  ".to_string(),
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
        .expect_err("空のカード名はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        // 不正な下4桁
        for bad_last4 in ["123", "12345", "12ab", "１２３４"] {
            let err = create_card(
                &pool,
                CreateCardInput {
                    name: "テストカード".to_string(),
                    issuer: CardIssuer::Other,
                    kind: CardKind::Credit,
                    closing_day: 31,
                    payment_day: 27,
                    payment_month_offset: 1,
                    last4: Some(bad_last4.to_string()),
                    email_tracking_since: None,
                    bank_withdrawal_keyword: None,
                    planned_cancel: false,
                    memo: None,
                },
            )
            .await
            .expect_err("不正な下4桁はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }

        // 不正な締め日・支払月オフセット
        let err = create_card(
            &pool,
            CreateCardInput {
                name: "テストカード".to_string(),
                issuer: CardIssuer::Other,
                kind: CardKind::Credit,
                closing_day: 32,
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
        .expect_err("締め日32はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));
    }
}
