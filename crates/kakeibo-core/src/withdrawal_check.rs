//! ゆうちょ銀行の出金明細と、過去のカード請求・ローン返済の突き合わせ(引き落としの確認)。
//!
//! 対象は、実際の支払日(`actual_payment_on`)が基準日以前であり、かつ取り込んだ銀行明細
//! (`bank_imports`)のいずれかの期間 `[period_start, period_end]` 内にある支払い。
//! 比較前に長音・ハイフン・小書き文字・半角カナ・空白の揺れを正規化してから部分一致で探す。

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use unicode_normalization::UnicodeNormalization;

use crate::bank_import::{get_default_bank_account, BankTransactionKind};
use crate::billing::{billing_cycles_in_payment_range, generate_loan_schedule};
use crate::card::{list_cards, Card};
use crate::error::Result;
use crate::expense::{PaymentMethod, TransactionStatus};
use crate::loan::list_loan_records;
use crate::time::{format_date, parse_date_db};

/// 引き落とし日の照合許容差(支払日の前後 5 日以内)。
pub const WITHDRAWAL_MATCH_DAY_WINDOW: i64 = 5;

/// 引き落とし確認の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WithdrawalCheckStatus {
    /// 対応する出金が見つかり、金額も一致した。
    Matched,
    /// 対応する出金が見つかったが、計算上の請求額と実際の出金額が違う。
    AmountMismatch,
    /// 対象期間内の出金に見つからない。
    Missing,
}

/// カードごと・支払日ごとの引き落とし確認結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WithdrawalCheckItem {
    pub card_id: i64,
    pub card_name: String,
    pub keyword: String,
    pub scheduled_payment_on: NaiveDate,
    pub actual_payment_on: NaiveDate,
    /// アプリ計算上の請求・返済額(円)。
    pub expected_amount: i64,
    /// 該当請求サイクルの要確認(`NEEDS_REVIEW`)明細額(参考値)。
    pub needs_review_amount: i64,
    pub status: WithdrawalCheckStatus,
    /// 銀行明細の実際の出金額(見つからない場合は `None`)。
    pub actual_amount: Option<i64>,
    /// 銀行明細の実際の出金日(見つからない場合は `None`)。
    pub actual_transacted_on: Option<NaiveDate>,
    pub bank_transaction_id: Option<i64>,
    pub bank_description: Option<String>,
}

/// 引き落とし確認用の文字列正規化。
///
/// 全角/半角・ひらがな/カタカナ・長音と各種ハイフン・小書きカナと大書きカナ・空白の揺れを吸収する。
/// 例:
/// - `ﾗｸﾃﾝｶ-ﾄﾞ` / `ラクテンカード` / `ラクテンカ-ド` -> `ラクテンカード`
/// - `ｼﾞｴ-ｼ-ﾋﾞ-` / `ジェーシービー` / `ジエ-シ-ビ-` -> `ジエーシービー`
/// - `ﾍﾟｲﾃﾞｨ` / `ペイディ` / `ペイデイ` -> `ペイデイ`
pub fn normalize_withdrawal_keyword(raw: &str) -> String {
    let nfkc: String = raw.nfkc().collect();
    let lowered = nfkc.to_lowercase();
    let mut out = String::with_capacity(lowered.len());

    for ch in lowered.chars() {
        if ch.is_whitespace() {
            continue;
        }
        // ひらがな (ぁ..=ゖ) をカタカナへ統一
        let ch = if ('\u{3041}'..='\u{3096}').contains(&ch) {
            char::from_u32(ch as u32 + 0x60).unwrap_or(ch)
        } else {
            ch
        };
        // 長音・各種ハイフン/ダッシュを長音記号 `ー` に統一し、小書きカナを大書きカナへ統一
        let unified = match ch {
            'ー' | '-' | '−' | '‐' | '‑' | '‒' | '–' | '—' | '―' => 'ー',
            'ァ' => 'ア',
            'ィ' => 'イ',
            'ゥ' => 'ウ',
            'ェ' => 'エ',
            'ォ' => 'オ',
            'ッ' => 'ツ',
            'ャ' => 'ヤ',
            'ュ' => 'ユ',
            'ョ' => 'ヨ',
            'ヮ' => 'ワ',
            'ヵ' => 'カ',
            'ヶ' => 'ケ',
            other => other,
        };
        out.push(unified);
    }

    out
}

#[derive(Debug, FromRow)]
struct BankImportPeriodRow {
    period_start: String,
    period_end: String,
}

#[derive(Debug, FromRow)]
struct BankWithdrawalRow {
    id: i64,
    transacted_on: String,
    withdrawal: i64,
    description: String,
}

#[derive(Debug)]
struct BankWithdrawal {
    id: i64,
    transacted_on: NaiveDate,
    amount: i64,
    description: String,
    description_normalized_for_match: String,
}

#[derive(Debug, FromRow)]
struct PeriodSumRow {
    billed_amount: i64,
    needs_review_amount: i64,
}

struct ExpectedWithdrawal {
    card_id: i64,
    card_name: String,
    keyword: String,
    keyword_normalized: String,
    scheduled_payment_on: NaiveDate,
    actual_payment_on: NaiveDate,
    expected_amount: i64,
    needs_review_amount: i64,
}

fn is_in_any_period(date: NaiveDate, periods: &[(NaiveDate, NaiveDate)]) -> bool {
    periods
        .iter()
        .any(|&(start, end)| date >= start && date <= end)
}

async fn sum_card_period(
    pool: &SqlitePool,
    card_id: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> Result<PeriodSumRow> {
    let row: PeriodSumRow = sqlx::query_as(
        "SELECT \
            COALESCE(SUM(CASE WHEN status != ? THEN amount ELSE 0 END), 0) AS billed_amount, \
            COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) AS needs_review_amount \
         FROM transactions \
         WHERE card_id = ? \
           AND payment_method = ? \
           AND used_on >= ? AND used_on <= ? \
           AND status != ?",
    )
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(card_id)
    .bind(PaymentMethod::Card.as_str())
    .bind(format_date(period_start))
    .bind(format_date(period_end))
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// 取り込んだゆうちょ銀行明細の期間内にある過去のカード請求・ローン返済を照合する。
///
/// 結果は実際の支払日の新しい順・カード ID 昇順で返す。
pub async fn check_withdrawals(
    pool: &SqlitePool,
    today: NaiveDate,
) -> Result<Vec<WithdrawalCheckItem>> {
    let account = get_default_bank_account(pool).await?;

    let period_rows: Vec<BankImportPeriodRow> = sqlx::query_as(
        "SELECT period_start, period_end \
         FROM bank_imports \
         WHERE bank_account_id = ? \
           AND period_start IS NOT NULL AND period_end IS NOT NULL \
         ORDER BY period_start ASC",
    )
    .bind(account.id)
    .fetch_all(pool)
    .await?;

    if period_rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut periods: Vec<(NaiveDate, NaiveDate)> = Vec::with_capacity(period_rows.len());
    let mut min_start: Option<NaiveDate> = None;
    let mut max_end: Option<NaiveDate> = None;
    for row in period_rows {
        let s = parse_date_db(&row.period_start)?;
        let e = parse_date_db(&row.period_end)?;
        periods.push((s, e));
        min_start = Some(match min_start {
            Some(prev) => prev.min(s),
            None => s,
        });
        max_end = Some(match max_end {
            Some(prev) => prev.max(e),
            None => e,
        });
    }

    let (Some(range_start), Some(range_end_raw)) = (min_start, max_end) else {
        return Ok(Vec::new());
    };
    let range_end = range_end_raw.min(today);
    if range_start > range_end {
        return Ok(Vec::new());
    }

    // 対象口座の出金行を取得
    let withdrawal_rows: Vec<BankWithdrawalRow> = sqlx::query_as(
        "SELECT id, transacted_on, withdrawal, description \
         FROM bank_transactions \
         WHERE bank_account_id = ? AND kind = ? AND withdrawal > 0 \
         ORDER BY transacted_on ASC, id ASC",
    )
    .bind(account.id)
    .bind(BankTransactionKind::Withdrawal.as_str())
    .fetch_all(pool)
    .await?;

    let mut withdrawals: Vec<BankWithdrawal> = Vec::with_capacity(withdrawal_rows.len());
    for row in withdrawal_rows {
        let transacted_on = parse_date_db(&row.transacted_on)?;
        let normalized = normalize_withdrawal_keyword(&row.description);
        withdrawals.push(BankWithdrawal {
            id: row.id,
            transacted_on,
            amount: row.withdrawal,
            description: row.description,
            description_normalized_for_match: normalized,
        });
    }

    // 引き落とし文字が設定されているカード(過去の引き落としを確認するため無効カードも含める)
    let cards: Vec<Card> = list_cards(pool, true)
        .await?
        .into_iter()
        .filter(|c| {
            c.bank_withdrawal_keyword
                .as_deref()
                .map(normalize_withdrawal_keyword)
                .is_some_and(|k| !k.is_empty())
        })
        .collect();

    if cards.is_empty() {
        return Ok(Vec::new());
    }

    let loans = list_loan_records(pool, false).await?;

    // (card_id, actual_payment_on) ごとに期待する引き落とし額を集約する
    // 同じカード・同じ支払日にカード請求と紐づくローン/分割がある場合は合算して 1 件として照合する。
    let mut expected_map: BTreeMap<(i64, NaiveDate), ExpectedWithdrawal> = BTreeMap::new();

    for card in &cards {
        let Some(keyword) = card.bank_withdrawal_keyword.as_deref() else {
            continue;
        };
        let keyword_normalized = normalize_withdrawal_keyword(keyword);
        if keyword_normalized.is_empty() {
            continue;
        }

        // 1. カード請求
        let cycles = billing_cycles_in_payment_range(range_start, range_end, card.billing_rule())?;
        for cycle in cycles {
            if cycle.actual_payment_on > today
                || !is_in_any_period(cycle.actual_payment_on, &periods)
            {
                continue;
            }
            let agg = sum_card_period(pool, card.id, cycle.period_start, cycle.period_end).await?;
            if agg.billed_amount > 0 {
                let entry = expected_map
                    .entry((card.id, cycle.actual_payment_on))
                    .or_insert_with(|| ExpectedWithdrawal {
                        card_id: card.id,
                        card_name: card.name.clone(),
                        keyword: keyword.to_string(),
                        keyword_normalized: keyword_normalized.clone(),
                        scheduled_payment_on: cycle.scheduled_payment_on,
                        actual_payment_on: cycle.actual_payment_on,
                        expected_amount: 0,
                        needs_review_amount: 0,
                    });
                entry.expected_amount += agg.billed_amount;
                entry.needs_review_amount += agg.needs_review_amount;
            }
        }

        // 2. このカードに紐づく有効なローン・分割払いの返済
        for loan in loans.iter().filter(|l| l.card_id == Some(card.id)) {
            let schedule = generate_loan_schedule(loan.schedule_rule())?;
            for inst in schedule {
                if inst.actual_payment_on < range_start
                    || inst.actual_payment_on > range_end
                    || inst.actual_payment_on > today
                    || !is_in_any_period(inst.actual_payment_on, &periods)
                {
                    continue;
                }
                let entry = expected_map
                    .entry((card.id, inst.actual_payment_on))
                    .or_insert_with(|| ExpectedWithdrawal {
                        card_id: card.id,
                        card_name: card.name.clone(),
                        keyword: keyword.to_string(),
                        keyword_normalized: keyword_normalized.clone(),
                        scheduled_payment_on: inst.scheduled_payment_on,
                        actual_payment_on: inst.actual_payment_on,
                        expected_amount: 0,
                        needs_review_amount: 0,
                    });
                entry.expected_amount += inst.amount;
            }
        }
    }

    // 支払日昇順・カード ID 昇順で決定的に 1 対 1 照合する
    let mut expected_list: Vec<ExpectedWithdrawal> = expected_map.into_values().collect();
    expected_list.sort_by(|a, b| {
        a.actual_payment_on
            .cmp(&b.actual_payment_on)
            .then_with(|| a.card_id.cmp(&b.card_id))
    });

    let mut used_withdrawal_ids: HashSet<i64> = HashSet::new();
    let mut results: Vec<WithdrawalCheckItem> = Vec::with_capacity(expected_list.len());

    for expected in expected_list {
        let mut best_match: Option<&BankWithdrawal> = None;
        let mut best_rank: Option<(u8, i64, i64)> = None;

        for w in &withdrawals {
            if used_withdrawal_ids.contains(&w.id) {
                continue;
            }
            let day_diff = (w.transacted_on - expected.actual_payment_on)
                .num_days()
                .abs();
            if day_diff > WITHDRAWAL_MATCH_DAY_WINDOW {
                continue;
            }
            if !w
                .description_normalized_for_match
                .contains(&expected.keyword_normalized)
            {
                continue;
            }

            let amount_mismatch_rank: u8 = if w.amount == expected.expected_amount {
                0
            } else {
                1
            };
            let rank = (amount_mismatch_rank, day_diff, w.id);
            if best_rank.is_none_or(|prev| rank < prev) {
                best_rank = Some(rank);
                best_match = Some(w);
            }
        }

        if let Some(matched) = best_match {
            used_withdrawal_ids.insert(matched.id);
            let status = if matched.amount == expected.expected_amount {
                WithdrawalCheckStatus::Matched
            } else {
                WithdrawalCheckStatus::AmountMismatch
            };
            results.push(WithdrawalCheckItem {
                card_id: expected.card_id,
                card_name: expected.card_name,
                keyword: expected.keyword,
                scheduled_payment_on: expected.scheduled_payment_on,
                actual_payment_on: expected.actual_payment_on,
                expected_amount: expected.expected_amount,
                needs_review_amount: expected.needs_review_amount,
                status,
                actual_amount: Some(matched.amount),
                actual_transacted_on: Some(matched.transacted_on),
                bank_transaction_id: Some(matched.id),
                bank_description: Some(matched.description.clone()),
            });
        } else {
            results.push(WithdrawalCheckItem {
                card_id: expected.card_id,
                card_name: expected.card_name,
                keyword: expected.keyword,
                scheduled_payment_on: expected.scheduled_payment_on,
                actual_payment_on: expected.actual_payment_on,
                expected_amount: expected.expected_amount,
                needs_review_amount: expected.needs_review_amount,
                status: WithdrawalCheckStatus::Missing,
                actual_amount: None,
                actual_transacted_on: None,
                bank_transaction_id: None,
                bank_description: None,
            });
        }
    }

    // 新しい支払日を先頭にする
    results.sort_by(|a, b| {
        b.actual_payment_on
            .cmp(&a.actual_payment_on)
            .then_with(|| a.card_id.cmp(&b.card_id))
    });

    Ok(results)
}

/// カードごとの直近の引き落とし確認結果を返す。
pub async fn list_latest_card_withdrawal_checks(
    pool: &SqlitePool,
    today: NaiveDate,
) -> Result<Vec<WithdrawalCheckItem>> {
    let all = check_withdrawals(pool, today).await?;
    let mut seen: HashSet<i64> = HashSet::new();
    let mut latest = Vec::new();
    for item in all {
        if seen.insert(item.card_id) {
            latest.push(item);
        }
    }
    Ok(latest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank_import::import_bank_csv;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, CreateManualExpenseInput};
    use crate::loan::{create_loan, CreateLoanInput, LoanKind};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn first_expense_cat(pool: &SqlitePool) -> i64 {
        list_categories(pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ")[0]
            .id
    }

    #[test]
    fn normalizes_withdrawal_keywords_absorbing_kana_long_vowel_and_small_kana() {
        assert_eq!(
            normalize_withdrawal_keyword("ﾗｸﾃﾝｶ-ﾄﾞ"),
            normalize_withdrawal_keyword("ラクテンカード")
        );
        assert_eq!(
            normalize_withdrawal_keyword("ラクテンカ-ド"),
            "ラクテンカード"
        );
        assert_eq!(
            normalize_withdrawal_keyword("ｼﾞｴ-ｼ-ﾋﾞ-"),
            normalize_withdrawal_keyword("ジェーシービー")
        );
        assert_eq!(
            normalize_withdrawal_keyword("ﾍﾟｲﾃﾞｨ"),
            normalize_withdrawal_keyword("ペイデイ")
        );
        assert_eq!(
            normalize_withdrawal_keyword("ﾐﾂｲｽﾐﾄﾓ ｶｰﾄﾞ"),
            normalize_withdrawal_keyword("ミツイスミトモカ-ド")
        );
        assert!(normalize_withdrawal_keyword("口座振替 ﾗｸﾃﾝｶｰﾄﾞ(ｶ")
            .contains(&normalize_withdrawal_keyword("ラクテンカ-ド")));
    }

    #[tokio::test]
    async fn checks_withdrawals_for_matched_mismatch_missing_and_5_day_window() {
        let pool = open_in_memory().await.expect("メモリDB");
        let account = get_default_bank_account(&pool).await.expect("口座");
        let cat_id = first_expense_cat(&pool).await;

        // 楽天(月末締め翌月27日払い): 10月利用 12,000円 -> 支払日 2026-11-27(金)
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
        .expect("楽天");

        // JCB(15日締め翌月10日払い): 10/10利用 8,000円 -> 支払日 2026-11-10(火)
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
                bank_withdrawal_keyword: Some("ジエ-シ-ビ-".to_string()),
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("JCB");

        // ペイディ(月末締め翌月27日払い): 10月利用 5,000円 -> 支払日 2026-11-27(金)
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
                bank_withdrawal_keyword: Some("ペイデイ".to_string()),
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("ペイディ");

        // オリコ(ローン紐付け): 11/27 に 25,000円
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
                bank_withdrawal_keyword: Some("オリコ".to_string()),
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("オリコ");

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 15),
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

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 10),
                amount: 8_000,
                shop_name: "JCB買い物".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(jcb.id),
                memo: None,
            },
        )
        .await
        .expect("JCB明細");

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 20),
                amount: 5_000,
                shop_name: "ペイディ買い物".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(paidy.id),
                memo: None,
            },
        )
        .await
        .expect("ペイディ明細");

        create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                card_id: Some(orico.id),
                kind: LoanKind::Loan,
                total_amount: 50_000,
                monthly_amount: 25_000,
                first_payment_on: ymd(2026, 11, 27),
                payment_count: 2,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("オリコローン");

        // ゆうちょ CSV (2026-11-01 〜 2026-12-05):
        // - 11/15 (5日後・ギリギリ許容): ｼﾞｪｰｼｰﾋﾞｰ 9,500円 -> 金額違い(計算 8,000 / 実際 9,500)
        // - 11/27 (当日): ﾗｸﾃﾝｶｰﾄﾞ 12,000円 -> 問題なし
        // - 11/27 (当日): ｵﾘｺ 25,000円 -> 問題なし(ローン照合)
        // - 12/03 (6日後・5日超): ﾍﾟｲﾃﾞｨ 5,000円 -> 期間外のためペイディは「見つからない」
        let csv = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/11/01,100000,,キュウヨ,200000\n\
2026/11/15,,9500,口座振替 ｼﾞｪｰｼｰﾋﾞｰ,190500\n\
2026/11/27,,12000,自払 ﾗｸﾃﾝｶｰﾄﾞ,178500\n\
2026/11/27,,25000,自払 ｵﾘｺ,153500\n\
2026/12/03,,5000,自払 ﾍﾟｲﾃﾞｨ,148500\n\
2026/12/05,1000,,利息,149500\n";

        import_bank_csv(&pool, account.id, "yucho_nov.csv", csv.as_bytes())
            .await
            .expect("銀行CSV取り込み");

        let results = check_withdrawals(&pool, ymd(2026, 12, 23))
            .await
            .expect("引き落とし確認");
        assert_eq!(results.len(), 4);

        let find = |card_id: i64| -> &WithdrawalCheckItem {
            results
                .iter()
                .find(|r| r.card_id == card_id)
                .expect("対象カードの結果があること")
        };

        let r_rakuten = find(rakuten.id);
        assert_eq!(r_rakuten.status, WithdrawalCheckStatus::Matched);
        assert_eq!(r_rakuten.expected_amount, 12_000);
        assert_eq!(r_rakuten.actual_amount, Some(12_000));

        let r_orico = find(orico.id);
        assert_eq!(r_orico.status, WithdrawalCheckStatus::Matched);
        assert_eq!(r_orico.expected_amount, 25_000);
        assert_eq!(r_orico.actual_amount, Some(25_000));

        let r_jcb = find(jcb.id);
        assert_eq!(r_jcb.status, WithdrawalCheckStatus::AmountMismatch);
        assert_eq!(r_jcb.expected_amount, 8_000);
        assert_eq!(r_jcb.actual_amount, Some(9_500));
        assert_eq!(r_jcb.actual_transacted_on, Some(ymd(2026, 11, 15)));

        let r_paidy = find(paidy.id);
        assert_eq!(r_paidy.status, WithdrawalCheckStatus::Missing);
        assert_eq!(r_paidy.expected_amount, 5_000);
        assert_eq!(r_paidy.actual_amount, None);
    }
}
