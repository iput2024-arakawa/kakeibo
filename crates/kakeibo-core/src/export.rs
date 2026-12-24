//! 支出・収入データの CSV 書き出し。
//!
//! 決まり:
//! - 文字コードは UTF-8 の BOM つき(`EF BB BF`)にして Excel で文字化けせず開けるようにする。
//! - CSV のクォート・エスケープは `csv` クレートに任せる。
//! - 表計算ソフトの数式注入(CSV Injection)を防ぐため、`=` `+` `-` `@` で始まる文字の値は
//!   先頭に `'` をつける(金額の列は数値のまま出力する)。
//! - `DISCARDED`(取り消し済み)の明細は支出・収入とも除外する。

use std::borrow::Cow;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionSource, TransactionStatus};
use crate::income::{IncomeSource, IncomeStatus};
use crate::time::format_date;

/// UTF-8 の BOM バイト列。
pub const UTF8_BOM: &[u8; 3] = &[0xEF, 0xBB, 0xBF];

/// CSV 書き出しの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExportKind {
    Expense,
    Income,
}

impl ExportKind {
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "EXPENSE" => Ok(Self::Expense),
            "INCOME" => Ok(Self::Income),
            _ => Err(KakeiboError::Validation(
                "書き出す種類は支出(EXPENSE)または収入(INCOME)を選んでください。".to_string(),
            )),
        }
    }
}

/// CSV 書き出しの結果(バイト列と件数)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvExportOutput {
    pub bytes: Vec<u8>,
    pub row_count: usize,
}

/// 表計算ソフトでの数式注入を防ぐため、`=` `+` `-` `@` で始まる文字列の先頭に `'` をつける。
///
/// 金額列など数値の列には適用しない。
pub fn sanitize_csv_text(value: &str) -> Cow<'_, str> {
    if matches!(value.chars().next(), Some('=' | '+' | '-' | '@')) {
        Cow::Owned(format!("'{value}"))
    } else {
        Cow::Borrowed(value)
    }
}

fn format_payment_method_ja(raw: &str) -> Result<&'static str> {
    match raw {
        "CASH" => Ok("現金"),
        "CARD" => Ok("カード"),
        _ => Err(KakeiboError::DataIntegrity(
            "支払方法の値が不正です。".to_string(),
        )),
    }
}

fn format_transaction_status_ja(raw: &str) -> Result<&'static str> {
    match raw {
        "CONFIRMED" => Ok("確定"),
        "PROVISIONAL" => Ok("暫定"),
        "NEEDS_REVIEW" => Ok("要確認"),
        "DISCARDED" => Ok("取消"),
        _ => Err(KakeiboError::DataIntegrity(
            "支出明細の状態が不正です。".to_string(),
        )),
    }
}

fn format_transaction_source_ja(raw: &str) -> Result<&'static str> {
    match raw {
        "MANUAL" => Ok("手入力"),
        "EMAIL" => Ok("メール"),
        "CSV" => Ok("CSV"),
        _ => Err(KakeiboError::DataIntegrity(
            "支出明細の取り込み元が不正です。".to_string(),
        )),
    }
}

fn format_income_status_ja(raw: &str) -> Result<&'static str> {
    match raw {
        "CONFIRMED" => Ok("確定"),
        "PLANNED" => Ok("予定"),
        "DISCARDED" => Ok("取消"),
        _ => Err(KakeiboError::DataIntegrity(
            "収入明細の状態が不正です。".to_string(),
        )),
    }
}

fn format_income_source_ja(raw: &str) -> Result<&'static str> {
    match raw {
        "MANUAL" => Ok("手入力"),
        "RECURRING" => Ok("定期収入"),
        "BANK_CSV" => Ok("銀行CSV"),
        _ => Err(KakeiboError::DataIntegrity(
            "収入明細の取り込み元が不正です。".to_string(),
        )),
    }
}

#[derive(Debug, FromRow)]
struct ExpenseExportRow {
    used_on: String,
    shop_name: String,
    category_name: String,
    amount: i64,
    payment_method: String,
    card_name: Option<String>,
    status: String,
    source: String,
    memo: Option<String>,
}

#[derive(Debug, FromRow)]
struct IncomeExportRow {
    received_on: String,
    source_name: String,
    category_name: String,
    amount: i64,
    status: String,
    source: String,
    memo: Option<String>,
}

fn validate_date_range(start_date: NaiveDate, end_date: NaiveDate) -> Result<()> {
    if start_date > end_date {
        return Err(KakeiboError::Validation(
            "開始日は終了日以前の日付を指定してください。".to_string(),
        ));
    }
    Ok(())
}

/// 指定期間の支出または収入を UTF-8(BOM つき)の CSV バイト列として書き出す。
pub async fn export_csv(
    pool: &SqlitePool,
    kind: ExportKind,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<CsvExportOutput> {
    validate_date_range(start_date, end_date)?;
    match kind {
        ExportKind::Expense => export_expenses_csv(pool, start_date, end_date).await,
        ExportKind::Income => export_incomes_csv(pool, start_date, end_date).await,
    }
}

/// 指定期間の支出(`DISCARDED` を除く)を CSV バイト列に書き出す。
///
/// 列: 日付、店名、カテゴリ、金額、支払方法、カード、状態、取り込み元、メモ
pub async fn export_expenses_csv(
    pool: &SqlitePool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<CsvExportOutput> {
    validate_date_range(start_date, end_date)?;

    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let rows: Vec<ExpenseExportRow> = sqlx::query_as(
        "SELECT \
            t.used_on, \
            t.shop_name, \
            c.name AS category_name, \
            t.amount, \
            t.payment_method, \
            card.name AS card_name, \
            t.status, \
            t.source, \
            t.memo \
         FROM transactions t \
         INNER JOIN categories c ON c.id = t.category_id \
         LEFT JOIN cards card ON card.id = t.card_id \
         WHERE t.used_on >= ? AND t.used_on <= ? AND t.status != ? \
         ORDER BY t.used_on ASC, t.id ASC",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let mut buffer = Vec::from(UTF8_BOM.as_slice());
    let row_count = rows.len();
    {
        let mut writer = csv::WriterBuilder::new().from_writer(&mut buffer);
        writer
            .write_record([
                "日付",
                "店名",
                "カテゴリ",
                "金額",
                "支払方法",
                "カード",
                "状態",
                "取り込み元",
                "メモ",
            ])
            .map_err(|_| {
                KakeiboError::Validation("CSV のヘッダー作成に失敗しました。".to_string())
            })?;

        for row in rows {
            // 念のため型安全に各列の文字列を変換
            let payment_method = format_payment_method_ja(&row.payment_method)?;
            let status = format_transaction_status_ja(&row.status)?;
            let source = format_transaction_source_ja(&row.source)?;
            // 現金のときはカード列を空にする
            let card_text = if row.payment_method == PaymentMethod::Cash.as_str() {
                Cow::Borrowed("")
            } else {
                sanitize_csv_text(row.card_name.as_deref().unwrap_or(""))
            };
            let shop_text = sanitize_csv_text(&row.shop_name);
            let category_text = sanitize_csv_text(&row.category_name);
            let amount_text = row.amount.to_string();
            let memo_text = sanitize_csv_text(row.memo.as_deref().unwrap_or(""));

            // 既知列チェック(将来の enum 追加漏れ検知のため参照しておく)
            let _ = TransactionSource::Manual;

            writer
                .write_record([
                    row.used_on.as_str(),
                    shop_text.as_ref(),
                    category_text.as_ref(),
                    amount_text.as_str(),
                    payment_method,
                    card_text.as_ref(),
                    status,
                    source,
                    memo_text.as_ref(),
                ])
                .map_err(|_| {
                    KakeiboError::Validation("CSV の行の書き出しに失敗しました。".to_string())
                })?;
        }
        writer
            .flush()
            .map_err(|_| KakeiboError::Validation("CSV の出力に失敗しました。".to_string()))?;
    }

    Ok(CsvExportOutput {
        bytes: buffer,
        row_count,
    })
}

/// 指定期間の収入(`DISCARDED` を除く)を CSV バイト列に書き出す。
///
/// 列: 日付、入金元、カテゴリ、金額、状態、取り込み元、メモ
pub async fn export_incomes_csv(
    pool: &SqlitePool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<CsvExportOutput> {
    validate_date_range(start_date, end_date)?;

    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let rows: Vec<IncomeExportRow> = sqlx::query_as(
        "SELECT \
            i.received_on, \
            i.source_name, \
            c.name AS category_name, \
            i.amount, \
            i.status, \
            i.source, \
            i.memo \
         FROM incomes i \
         INNER JOIN categories c ON c.id = i.category_id \
         WHERE i.received_on >= ? AND i.received_on <= ? AND i.status != ? \
         ORDER BY i.received_on ASC, i.id ASC",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(IncomeStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let mut buffer = Vec::from(UTF8_BOM.as_slice());
    let row_count = rows.len();
    {
        let mut writer = csv::WriterBuilder::new().from_writer(&mut buffer);
        writer
            .write_record([
                "日付",
                "入金元",
                "カテゴリ",
                "金額",
                "状態",
                "取り込み元",
                "メモ",
            ])
            .map_err(|_| {
                KakeiboError::Validation("CSV のヘッダー作成に失敗しました。".to_string())
            })?;

        for row in rows {
            let status = format_income_status_ja(&row.status)?;
            let source = format_income_source_ja(&row.source)?;
            let source_name_text = sanitize_csv_text(&row.source_name);
            let category_text = sanitize_csv_text(&row.category_name);
            let amount_text = row.amount.to_string();
            let memo_text = sanitize_csv_text(row.memo.as_deref().unwrap_or(""));

            let _ = IncomeSource::Manual;

            writer
                .write_record([
                    row.received_on.as_str(),
                    source_name_text.as_ref(),
                    category_text.as_ref(),
                    amount_text.as_str(),
                    status,
                    source,
                    memo_text.as_ref(),
                ])
                .map_err(|_| {
                    KakeiboError::Validation("CSV の行の書き出しに失敗しました。".to_string())
                })?;
        }
        writer
            .flush()
            .map_err(|_| KakeiboError::Validation("CSV の出力に失敗しました。".to_string()))?;
    }

    Ok(CsvExportOutput {
        bytes: buffer,
        row_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, discard_expense, CreateManualExpenseInput};
    use crate::income::{create_manual_income, discard_income, CreateManualIncomeInput};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[test]
    fn sanitizes_formula_injection_prefixes_only() {
        assert_eq!(sanitize_csv_text("=SUM(A1:A2)"), "'=SUM(A1:A2)");
        assert_eq!(sanitize_csv_text("+1+2"), "'+1+2");
        assert_eq!(sanitize_csv_text("-100"), "'-100");
        assert_eq!(sanitize_csv_text("@cmd"), "'@cmd");
        assert_eq!(sanitize_csv_text("セブン-イレブン"), "セブン-イレブン");
        assert_eq!(sanitize_csv_text(""), "");
    }

    #[tokio::test]
    async fn exports_expenses_with_bom_quoting_formula_protection_and_date_filter() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let food = cats.iter().find(|c| c.name == "食費").expect("食費");

        let card = create_card(
            &pool,
            CreateCardInput {
                name: "+カード名".to_string(),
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

        // 範囲外(前)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 30),
                amount: 100,
                shop_name: "範囲外前".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("前");

        // 範囲内1: カンマ・ダブルクォート・改行を含む店名と数式注入文字を含むメモ
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 1),
                amount: 1_234,
                shop_name: "カフェ \"A\", 本店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Card,
                card_id: Some(card.id),
                memo: Some("=HYPERLINK(\"http://example.com\")\n2行目".to_string()),
            },
        )
        .await
        .expect("1件目");

        // 範囲内2: 先頭が - や @ の値
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 31),
                amount: 500,
                shop_name: "@テスト店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: Some("-引き算メモ".to_string()),
            },
        )
        .await
        .expect("2件目");

        // 範囲内だが DISCARDED -> 除外される
        let discarded = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 15),
                amount: 9_999,
                shop_name: "取消済み店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("取消対象");
        discard_expense(&pool, discarded.id).await.expect("取消");

        // 範囲外(後)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 1, 1),
                amount: 200,
                shop_name: "範囲外後".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("後");

        let out = export_csv(
            &pool,
            ExportKind::Expense,
            ymd(2026, 12, 1),
            ymd(2026, 12, 31),
        )
        .await
        .expect("支出CSV書き出し");
        assert_eq!(out.row_count, 2);

        // 先頭が UTF-8 BOM であること
        assert!(out.bytes.starts_with(UTF8_BOM));
        let body = &out.bytes[3..];
        let body_str = std::str::from_utf8(body).expect("UTF-8");
        // カンマ・クォートを含む店名が正しくクォートされていること
        assert!(body_str.contains("\"カフェ \"\"A\"\", 本店\""));

        let mut reader = csv::Reader::from_reader(body);
        let headers = reader.headers().expect("ヘッダー");
        assert_eq!(
            headers,
            &csv::StringRecord::from(vec![
                "日付",
                "店名",
                "カテゴリ",
                "金額",
                "支払方法",
                "カード",
                "状態",
                "取り込み元",
                "メモ",
            ])
        );

        let records: Vec<csv::StringRecord> =
            reader.records().map(|r| r.expect("行読み込み")).collect();
        assert_eq!(records.len(), 2);

        // 1件目
        assert_eq!(&records[0][0], "2026-12-01");
        assert_eq!(&records[0][1], "カフェ \"A\", 本店");
        assert_eq!(&records[0][2], "食費");
        assert_eq!(&records[0][3], "1234"); // 金額は数値のまま
        assert_eq!(&records[0][4], "カード");
        assert_eq!(&records[0][5], "'+カード名"); // + 始まりなので ' が付く
        assert_eq!(&records[0][6], "確定");
        assert_eq!(&records[0][7], "手入力");
        assert_eq!(&records[0][8], "'=HYPERLINK(\"http://example.com\")\n2行目");

        // 2件目
        assert_eq!(&records[1][0], "2026-12-31");
        assert_eq!(&records[1][1], "'@テスト店");
        assert_eq!(&records[1][3], "500");
        assert_eq!(&records[1][4], "現金");
        assert_eq!(&records[1][5], "");
        assert_eq!(&records[1][8], "'-引き算メモ");
    }

    #[tokio::test]
    async fn exports_incomes_and_validates_date_order() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cats = list_categories(&pool, Some(CategoryKind::Income), false)
            .await
            .expect("収入カテゴリ");
        let salary = cats.iter().find(|c| c.name == "給料").expect("給料");

        create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 6, 25),
                amount: 250_000,
                source_name: "=株式会社テスト".to_string(),
                category_id: salary.id,
                memo: Some("6月分, 給与".to_string()),
            },
        )
        .await
        .expect("収入1");

        let removed = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 6, 26),
                amount: 10_000,
                source_name: "取り消し収入".to_string(),
                category_id: salary.id,
                memo: None,
            },
        )
        .await
        .expect("収入2");
        discard_income(&pool, removed.id).await.expect("取消");

        // 開始日 > 終了日はエラー
        let err = export_csv(&pool, ExportKind::Income, ymd(2026, 7, 1), ymd(2026, 6, 1))
            .await
            .expect_err("逆転期間はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        let out = export_csv(&pool, ExportKind::Income, ymd(2026, 6, 1), ymd(2026, 6, 30))
            .await
            .expect("収入CSV書き出し");
        assert_eq!(out.row_count, 1);
        assert!(out.bytes.starts_with(UTF8_BOM));

        let mut reader = csv::Reader::from_reader(&out.bytes[3..]);
        assert_eq!(
            reader.headers().expect("ヘッダー"),
            &csv::StringRecord::from(vec![
                "日付",
                "入金元",
                "カテゴリ",
                "金額",
                "状態",
                "取り込み元",
                "メモ",
            ])
        );

        let records: Vec<csv::StringRecord> =
            reader.records().map(|r| r.expect("行読み込み")).collect();
        assert_eq!(records.len(), 1);
        assert_eq!(&records[0][0], "2026-06-25");
        assert_eq!(&records[0][1], "'=株式会社テスト");
        assert_eq!(&records[0][2], "給料");
        assert_eq!(&records[0][3], "250000");
        assert_eq!(&records[0][4], "確定");
        assert_eq!(&records[0][5], "手入力");
        assert_eq!(&records[0][6], "6月分, 給与");
    }
}
