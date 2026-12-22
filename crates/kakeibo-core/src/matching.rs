//! カード明細 CSV と既存明細(メール暫定・要確認・手入力)の突き合わせロジック(DB 非依存の純粋関数)。
//!
//! 旧実装では(利用日・金額・正規化店名)の完全一致グループ件数で突き合わせていたが、
//! メールと CSV では店名の表記が異なることが多いため、
//! 「同じカード・同じ利用日(許容日数定数で制御)・同じ金額」を候補にし、
//! 正規化済み店名の近さ(包含 > 共通文字割合)で決定的に 1 対 1 割り当てを行う。

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use crate::expense::{ReviewReason, TransactionStatus};

/// 利用日のずれの許容日数(実データを確認するまで 0 日とする)。
pub const MATCH_DATE_TOLERANCE_DAYS: i64 = 0;

/// 突き合わせ対象の CSV 1 行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvRowCandidate {
    /// 呼び出し元の CSV 行配列におけるインデックス(決定性のタイブレークにも使う)。
    pub row_index: usize,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    pub shop_name_normalized: String,
}

/// すでに以前の CSV で取り込み済みの明細(期間重複 CSV の二重登録防止用)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCsvCandidate {
    pub transaction_id: i64,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name_normalized: String,
}

/// CSV が先に取り込まれていた場合に、後から届いたメールと突き合わせる候補明細。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingCsvForEmail {
    pub transaction_id: i64,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name_normalized: String,
}

/// 突き合わせ相手となる既存明細の種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchTargetKind {
    /// メール由来の暫定明細(`PROVISIONAL`)。
    ProvisionalEmail,
    /// メール由来の要確認明細(`NEEDS_REVIEW`、`EMAIL_ONLY` など後の CSV で確定しうるもの)。
    NeedsReviewEmail,
    /// 手入力のカード払い確定明細(`MANUAL` かつ `CARD`)。
    ManualCard,
}

/// 突き合わせ相手となる既存明細。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingMatchTarget {
    pub transaction_id: i64,
    pub kind: MatchTargetKind,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name_normalized: String,
}

/// 正規化済み店名同士の近さスコア(大きいほど近い)。
///
/// 浮動小数点を使わずに決定的な順序比較を行うため、整数タプルで表現する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShopSimilarity {
    /// 3: 完全一致, 2: 一方が他方を含む, 1: 共通文字あり, 0: 共通文字なし
    pub tier: u8,
    /// 共通文字の割合(0..=10_000、Sørensen-Dice 係数の 10,000 倍)。
    pub ratio_bp: u32,
}

/// 正規化済み店名同士の近さを計算する。
///
/// 空白を除去した文字列同士で比較し、
/// 「完全一致 > 一方が他方を含む > 共通する文字の割合が高い」の順でスコア化する。
pub fn shop_name_similarity(a_normalized: &str, b_normalized: &str) -> ShopSimilarity {
    let a: String = a_normalized
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let b: String = b_normalized
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    if a.is_empty() || b.is_empty() {
        return ShopSimilarity {
            tier: 0,
            ratio_bp: 0,
        };
    }

    if a == b {
        return ShopSimilarity {
            tier: 3,
            ratio_bp: 10_000,
        };
    }

    let len_a = a.chars().count();
    let len_b = b.chars().count();

    let mut counts_a: HashMap<char, usize> = HashMap::new();
    for ch in a.chars() {
        *counts_a.entry(ch).or_insert(0) += 1;
    }

    let mut common = 0usize;
    for ch in b.chars() {
        if let Some(rem) = counts_a.get_mut(&ch) {
            if *rem > 0 {
                *rem -= 1;
                common += 1;
            }
        }
    }

    let total = len_a + len_b;
    let ratio_bp = (common * 2 * 10_000)
        .checked_div(total)
        .map_or(0, |v| u32::try_from(v).unwrap_or(10_000));

    if a.contains(&b) || b.contains(&a) {
        return ShopSimilarity { tier: 2, ratio_bp };
    }

    if common > 0 {
        ShopSimilarity { tier: 1, ratio_bp }
    } else {
        ShopSimilarity {
            tier: 0,
            ratio_bp: 0,
        }
    }
}

/// CSV と既存メール明細(暫定・要確認)の対応ペア。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedEmailMatch {
    pub transaction_id: i64,
    pub csv_row_index: usize,
}

/// CSV と手入力カード明細の対応ペア(既存手入力をそのまま残し、CSV 行は新規作成しない)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedManualTransaction {
    pub transaction_id: i64,
    pub csv_row_index: usize,
}

/// CSV にしかない行として新規作成する明細の判定結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCsvTransaction {
    pub csv_row_index: usize,
    pub status: TransactionStatus,
    pub review_reason: Option<ReviewReason>,
}

/// 突き合わせ処理の全体結果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileResult {
    /// 以前の CSV で取り込み済みの明細と対応し、二重登録を防ぐため除外した CSV 行インデックス。
    pub already_recorded_csv_indices: Vec<usize>,
    /// 暫定またはメール由来の要確認明細と対応し、`CONFIRMED` に更新すべきペア。
    pub confirmed_email_matches: Vec<ConfirmedEmailMatch>,
    /// 手入力のカード払い明細と対応したペア(手入力はそのまま維持し、CSV 行は作らない)。
    pub matched_manual_transactions: Vec<MatchedManualTransaction>,
    /// CSV にしかなく、新しく `source = CSV` の明細を作るべき行。
    pub new_csv_transactions: Vec<NewCsvTransaction>,
    /// CSV の期間内なのに対応しなかった暫定(`PROVISIONAL`)明細の ID(`NEEDS_REVIEW` / `EMAIL_ONLY` にする)。
    pub unmatched_provisional_ids: Vec<i64>,
}

/// 1 対 1 割り当ての候補エッジ。
struct CandidatePair {
    similarity: ShopSimilarity,
    date_diff_days: i64,
    existing_id: i64,
    csv_row_index: usize,
    existing_idx: usize,
}

/// CSV 行集合と既存明細集合の間で、日付・金額条件を満たすペアを店名の近さ順に 1 対 1 割り当てする。
///
/// 戻り値は `(csv_row_index, existing_idx)` の組一覧。
fn assign_one_to_one<'a, F>(
    csv_rows: &[&CsvRowCandidate],
    existing_len: usize,
    mut get_existing: F,
) -> Vec<(usize, usize)>
where
    F: FnMut(usize) -> (i64, NaiveDate, i64, &'a str),
{
    let mut existing_items: Vec<(i64, NaiveDate, i64, &'a str)> = Vec::with_capacity(existing_len);
    for idx in 0..existing_len {
        existing_items.push(get_existing(idx));
    }

    let mut pairs: Vec<CandidatePair> = Vec::new();
    for csv_row in csv_rows {
        for (existing_idx, (existing_id, existing_date, existing_amount, existing_shop)) in
            existing_items.iter().enumerate()
        {
            if csv_row.amount != *existing_amount {
                continue;
            }
            let date_diff_days = (csv_row.used_on - *existing_date).num_days().abs();
            if date_diff_days > MATCH_DATE_TOLERANCE_DAYS {
                continue;
            }
            let similarity = shop_name_similarity(&csv_row.shop_name_normalized, existing_shop);
            pairs.push(CandidatePair {
                similarity,
                date_diff_days,
                existing_id: *existing_id,
                csv_row_index: csv_row.row_index,
                existing_idx,
            });
        }
    }

    // 決定的ソート: 店名類似度(降順) -> 日付差(昇順) -> 既存明細ID(昇順) -> CSV行インデックス(昇順)
    pairs.sort_by(|a, b| {
        b.similarity
            .cmp(&a.similarity)
            .then_with(|| a.date_diff_days.cmp(&b.date_diff_days))
            .then_with(|| a.existing_id.cmp(&b.existing_id))
            .then_with(|| a.csv_row_index.cmp(&b.csv_row_index))
    });

    let mut used_csv: HashSet<usize> = HashSet::new();
    let mut used_existing: HashSet<usize> = HashSet::new();
    let mut matched = Vec::new();

    for pair in pairs {
        if used_csv.contains(&pair.csv_row_index) || used_existing.contains(&pair.existing_idx) {
            continue;
        }
        used_csv.insert(pair.csv_row_index);
        used_existing.insert(pair.existing_idx);
        matched.push((pair.csv_row_index, pair.existing_idx));
    }

    matched
}

/// 以前の CSV で取り込み済みの明細と対応する CSV 行インデックスを返す(プレビューと本取り込みで共有)。
pub fn match_already_recorded_indices(
    csv_rows: &[CsvRowCandidate],
    recorded_csv_rows: &[RecordedCsvCandidate],
) -> Vec<usize> {
    if csv_rows.is_empty() || recorded_csv_rows.is_empty() {
        return Vec::new();
    }
    let refs: Vec<&CsvRowCandidate> = csv_rows.iter().collect();
    let pairs = assign_one_to_one(&refs, recorded_csv_rows.len(), |idx| {
        let rec = &recorded_csv_rows[idx];
        (
            rec.transaction_id,
            rec.used_on,
            rec.amount,
            &rec.shop_name_normalized,
        )
    });
    let mut indices: Vec<usize> = pairs.into_iter().map(|(csv_idx, _)| csv_idx).collect();
    indices.sort_unstable();
    indices
}

/// CSV が先に取り込まれていた場合に、後から届いたメールの 1 利用と対応する CSV 明細 ID を選ぶ。
///
/// 同じカード(呼び出し側で絞り込み済み)・許容日数以内・同じ金額を条件とし、
/// 店名類似度(降順) → 日付差(昇順) → 明細 ID(昇順)で決定的に 1 件を返す。
pub fn find_matching_csv_for_email(
    usage_used_on: NaiveDate,
    usage_amount: i64,
    usage_shop_normalized: &str,
    candidates: &[ExistingCsvForEmail],
) -> Option<i64> {
    candidates
        .iter()
        .filter_map(|cand| {
            if cand.amount != usage_amount {
                return None;
            }
            let date_diff_days = (usage_used_on - cand.used_on).num_days().abs();
            if date_diff_days > MATCH_DATE_TOLERANCE_DAYS {
                return None;
            }
            let similarity =
                shop_name_similarity(usage_shop_normalized, &cand.shop_name_normalized);
            Some((similarity, date_diff_days, cand.transaction_id))
        })
        .max_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
        })
        .map(|(_, _, tx_id)| tx_id)
}

/// カード明細 CSV と既存明細の突き合わせを実行する(DB 非依存)。
pub fn reconcile_card_csv(
    csv_rows: &[CsvRowCandidate],
    recorded_csv_rows: &[RecordedCsvCandidate],
    match_targets: &[ExistingMatchTarget],
    email_tracking_since: Option<NaiveDate>,
) -> ReconcileResult {
    if csv_rows.is_empty() {
        return ReconcileResult::default();
    }

    let mut period_start = csv_rows[0].used_on;
    let mut period_end = csv_rows[0].used_on;
    for row in csv_rows.iter().skip(1) {
        period_start = period_start.min(row.used_on);
        period_end = period_end.max(row.used_on);
    }

    // 1. すでに以前の CSV で取り込み済みの行と対応づけて除く(二重登録防止)
    let already_recorded_csv_indices = match_already_recorded_indices(csv_rows, recorded_csv_rows);
    let recorded_set: HashSet<usize> = already_recorded_csv_indices.iter().copied().collect();

    let fresh_csv_rows: Vec<&CsvRowCandidate> = csv_rows
        .iter()
        .filter(|row| !recorded_set.contains(&row.row_index))
        .collect();

    // 2. 未対応の CSV 行と、メール暫定・メール要確認・手入力カード払いを 1 対 1 で対応づける
    let matched_pairs = assign_one_to_one(&fresh_csv_rows, match_targets.len(), |idx| {
        let target = &match_targets[idx];
        (
            target.transaction_id,
            target.used_on,
            target.amount,
            &target.shop_name_normalized,
        )
    });

    let mut matched_csv_set: HashSet<usize> = HashSet::new();
    let mut matched_target_set: HashSet<usize> = HashSet::new();
    let mut confirmed_email_matches = Vec::new();
    let mut matched_manual_transactions = Vec::new();

    for (csv_row_index, target_idx) in matched_pairs {
        matched_csv_set.insert(csv_row_index);
        matched_target_set.insert(target_idx);
        let target = &match_targets[target_idx];
        match target.kind {
            MatchTargetKind::ProvisionalEmail | MatchTargetKind::NeedsReviewEmail => {
                confirmed_email_matches.push(ConfirmedEmailMatch {
                    transaction_id: target.transaction_id,
                    csv_row_index,
                });
            }
            MatchTargetKind::ManualCard => {
                matched_manual_transactions.push(MatchedManualTransaction {
                    transaction_id: target.transaction_id,
                    csv_row_index,
                });
            }
        }
    }

    // 結果配列の順序を決定的に保つ
    confirmed_email_matches.sort_by_key(|m| (m.transaction_id, m.csv_row_index));
    matched_manual_transactions.sort_by_key(|m| (m.transaction_id, m.csv_row_index));

    // 3. CSV にしかない行 -> 新規明細 (email_tracking_since の前後で CONFIRMED / NEEDS_REVIEW を判定)
    let mut new_csv_transactions = Vec::new();
    for row in fresh_csv_rows {
        if matched_csv_set.contains(&row.row_index) {
            continue;
        }
        let is_untracked = match email_tracking_since {
            None => true,
            Some(since) => row.used_on < since,
        };
        let (status, review_reason) = if is_untracked {
            (TransactionStatus::Confirmed, None)
        } else {
            (TransactionStatus::NeedsReview, Some(ReviewReason::CsvOnly))
        };
        new_csv_transactions.push(NewCsvTransaction {
            csv_row_index: row.row_index,
            status,
            review_reason,
        });
    }
    new_csv_transactions.sort_by_key(|n| n.csv_row_index);

    // 4. CSV の期間内なのに対応しなかった暫定(PROVISIONAL)の行 -> NEEDS_REVIEW (EMAIL_ONLY)
    let mut unmatched_provisional_ids: Vec<i64> = match_targets
        .iter()
        .enumerate()
        .filter(|(idx, target)| {
            !matched_target_set.contains(idx)
                && target.kind == MatchTargetKind::ProvisionalEmail
                && target.used_on >= period_start
                && target.used_on <= period_end
        })
        .map(|(_, target)| target.transaction_id)
        .collect();
    unmatched_provisional_ids.sort_unstable();

    ReconcileResult {
        already_recorded_csv_indices,
        confirmed_email_matches,
        matched_manual_transactions,
        new_csv_transactions,
        unmatched_provisional_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_name::normalize_shop_name;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    fn csv_row(row_index: usize, used_on: NaiveDate, amount: i64, shop: &str) -> CsvRowCandidate {
        CsvRowCandidate {
            row_index,
            used_on,
            amount,
            shop_name: shop.to_string(),
            shop_name_normalized: normalize_shop_name(shop),
        }
    }

    fn recorded(
        transaction_id: i64,
        used_on: NaiveDate,
        amount: i64,
        shop: &str,
    ) -> RecordedCsvCandidate {
        RecordedCsvCandidate {
            transaction_id,
            used_on,
            amount,
            shop_name_normalized: normalize_shop_name(shop),
        }
    }

    fn target(
        transaction_id: i64,
        kind: MatchTargetKind,
        used_on: NaiveDate,
        amount: i64,
        shop: &str,
    ) -> ExistingMatchTarget {
        ExistingMatchTarget {
            transaction_id,
            kind,
            used_on,
            amount,
            shop_name_normalized: normalize_shop_name(shop),
        }
    }

    #[test]
    fn shop_similarity_ranks_exact_over_containment_over_char_overlap() {
        let exact = shop_name_similarity(
            &normalize_shop_name("セブンイレブン"),
            &normalize_shop_name("ｾﾌﾞﾝ イレブン"),
        );
        let contained = shop_name_similarity(
            &normalize_shop_name("amazon.co.jp"),
            &normalize_shop_name("AMAZON"),
        );
        let partial_high = shop_name_similarity(
            &normalize_shop_name("セブン-イレブン渋谷店"),
            &normalize_shop_name("セブンイレブン"),
        );
        let partial_low = shop_name_similarity(
            &normalize_shop_name("セブンカードサービス渋谷店"),
            &normalize_shop_name("セブンイレブン"),
        );
        let none = shop_name_similarity(
            &normalize_shop_name("カフェ"),
            &normalize_shop_name("ローソン"),
        );

        assert!(exact > contained);
        assert!(contained > partial_high);
        assert!(partial_high > partial_low);
        assert!(partial_low > none);
        assert_eq!(none.tier, 0);
    }

    #[test]
    fn matches_same_day_same_amount_two_items_with_different_shop_spellings() {
        // 同じ日・同じ額(1,500円)が2件あり、メールとCSVで店名の書き方が違うケース
        let csv = vec![
            csv_row(0, ymd(2026, 12, 10), 1_500, "ｾﾌﾞﾝ-ｲﾚﾌﾞﾝ 渋谷駅前店"),
            csv_row(1, ymd(2026, 12, 10), 1_500, "STARBUCKS COFFEE JAPAN"),
        ];
        let targets = vec![
            target(
                10,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 10),
                1_500,
                "スターバックス",
            ),
            target(
                20,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 10),
                1_500,
                "セブンイレブン",
            ),
        ];

        // 念のため英語/日本語で完全に共通文字がない「スターバックス vs STARBUCKS」も、
        // セブン側が高い類似度で先に(csv 0 <-> id 20)と結ばれるため、残り同士(csv 1 <-> id 10)が正しく対応する！
        let res = reconcile_card_csv(&csv, &[], &targets, Some(ymd(2026, 12, 1)));
        assert_eq!(
            res.confirmed_email_matches,
            vec![
                ConfirmedEmailMatch {
                    transaction_id: 10,
                    csv_row_index: 1,
                },
                ConfirmedEmailMatch {
                    transaction_id: 20,
                    csv_row_index: 0,
                },
            ]
        );
        assert!(res.new_csv_transactions.is_empty());
        assert!(res.unmatched_provisional_ids.is_empty());
    }

    #[test]
    fn breaks_exact_ties_deterministically_by_smallest_transaction_id() {
        let csv = vec![csv_row(0, ymd(2026, 12, 10), 500, "サンプル店")];
        let targets = vec![
            target(
                30,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 10),
                500,
                "サンプル店",
            ),
            target(
                12,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 10),
                500,
                "サンプル店",
            ),
        ];

        let res = reconcile_card_csv(&csv, &[], &targets, Some(ymd(2026, 12, 1)));
        assert_eq!(
            res.confirmed_email_matches,
            vec![ConfirmedEmailMatch {
                transaction_id: 12,
                csv_row_index: 0,
            }]
        );
        assert_eq!(res.unmatched_provisional_ids, vec![30]);
    }

    #[test]
    fn handles_count_mismatch_both_csv_heavy_and_email_heavy() {
        // 12/10 1,000円: メール1件 vs CSV2件 -> 1件確定 + 1件 CSV_ONLY
        // 12/12 2,000円: メール2件 vs CSV1件 -> 1件確定 + 1件 EMAIL_ONLY
        let csv = vec![
            csv_row(0, ymd(2026, 12, 10), 1_000, "カフェテスト本店"),
            csv_row(1, ymd(2026, 12, 10), 1_000, "謎のショップ"),
            csv_row(2, ymd(2026, 12, 12), 2_000, "ドラッグストアA"),
        ];
        let targets = vec![
            target(
                101,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 10),
                1_000,
                "カフェテスト",
            ),
            target(
                201,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 12),
                2_000,
                "ドラッグストアB",
            ),
            target(
                202,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 12),
                2_000,
                "ドラッグストアA",
            ),
        ];

        let res = reconcile_card_csv(&csv, &[], &targets, Some(ymd(2026, 12, 1)));
        assert_eq!(
            res.confirmed_email_matches,
            vec![
                ConfirmedEmailMatch {
                    transaction_id: 101,
                    csv_row_index: 0,
                },
                ConfirmedEmailMatch {
                    transaction_id: 202,
                    csv_row_index: 2,
                },
            ]
        );
        assert_eq!(
            res.new_csv_transactions,
            vec![NewCsvTransaction {
                csv_row_index: 1,
                status: TransactionStatus::NeedsReview,
                review_reason: Some(ReviewReason::CsvOnly),
            }]
        );
        assert_eq!(res.unmatched_provisional_ids, vec![201]);
    }

    #[test]
    fn excludes_already_recorded_csv_rows_for_overlapping_periods() {
        // 期間の重なるCSV: 12/05 は前回CSVで取り込み済み。12/08 は同日同額が既取り込み1件+新規1件。
        let csv = vec![
            csv_row(0, ymd(2026, 12, 5), 3_000, "スーパーA"),
            csv_row(1, ymd(2026, 12, 8), 800, "カフェX"),
            csv_row(2, ymd(2026, 12, 8), 800, "カフェY"),
        ];
        let recorded_rows = vec![
            recorded(1, ymd(2026, 12, 5), 3_000, "スーパーA"),
            recorded(2, ymd(2026, 12, 8), 800, "カフェX"),
        ];
        let targets = vec![target(
            50,
            MatchTargetKind::NeedsReviewEmail,
            ymd(2026, 12, 8),
            800,
            "カフェY",
        )];

        let res = reconcile_card_csv(&csv, &recorded_rows, &targets, Some(ymd(2026, 12, 1)));
        assert_eq!(res.already_recorded_csv_indices, vec![0, 1]);
        // 過去に EMAIL_ONLY で要確認になっていた id=50 が次の CSV で CONFIRMED に戻る
        assert_eq!(
            res.confirmed_email_matches,
            vec![ConfirmedEmailMatch {
                transaction_id: 50,
                csv_row_index: 2,
            }]
        );
        assert!(res.new_csv_transactions.is_empty());
        assert!(res.unmatched_provisional_ids.is_empty());
    }

    #[test]
    fn respects_email_tracking_since_boundary_and_null() {
        let csv = vec![
            csv_row(0, ymd(2026, 12, 9), 1_000, "開始日前日の店"),
            csv_row(1, ymd(2026, 12, 10), 2_000, "開始日当日の店"),
            csv_row(2, ymd(2026, 12, 11), 3_000, "開始日翌日の店"),
        ];

        // email_tracking_since = Some(2026-12-10): 前日は CONFIRMED、当日以降は CSV_ONLY で NEEDS_REVIEW
        let tracked = reconcile_card_csv(&csv, &[], &[], Some(ymd(2026, 12, 10)));
        assert_eq!(
            tracked.new_csv_transactions,
            vec![
                NewCsvTransaction {
                    csv_row_index: 0,
                    status: TransactionStatus::Confirmed,
                    review_reason: None,
                },
                NewCsvTransaction {
                    csv_row_index: 1,
                    status: TransactionStatus::NeedsReview,
                    review_reason: Some(ReviewReason::CsvOnly),
                },
                NewCsvTransaction {
                    csv_row_index: 2,
                    status: TransactionStatus::NeedsReview,
                    review_reason: Some(ReviewReason::CsvOnly),
                },
            ]
        );

        // email_tracking_since = None: すべて CONFIRMED
        let untracked = reconcile_card_csv(&csv, &[], &[], None);
        assert!(untracked
            .new_csv_transactions
            .iter()
            .all(|n| n.status == TransactionStatus::Confirmed && n.review_reason.is_none()));
    }

    #[test]
    fn matches_manual_card_expense_without_creating_duplicate_and_ignores_unmatched_manual() {
        let csv = vec![
            csv_row(0, ymd(2026, 12, 5), 4_500, "テストレストラン渋谷"),
            csv_row(1, ymd(2026, 12, 15), 1_200, "書店サンプル"),
        ];
        let targets = vec![
            target(
                70,
                MatchTargetKind::ManualCard,
                ymd(2026, 12, 5),
                4_500,
                "テストレストラン",
            ),
            // CSV期間内だがCSVに載っていない手入力は EMAIL_ONLY にしない
            target(
                71,
                MatchTargetKind::ManualCard,
                ymd(2026, 12, 10),
                9_999,
                "別の手入力店",
            ),
            // CSV期間外の暫定行も EMAIL_ONLY にしない
            target(
                72,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 20),
                3_000,
                "期間外の暫定店",
            ),
            // CSV期間内の未対応暫定行は EMAIL_ONLY にする
            target(
                73,
                MatchTargetKind::ProvisionalEmail,
                ymd(2026, 12, 12),
                2_500,
                "期間内の未対応暫定店",
            ),
        ];

        let res = reconcile_card_csv(&csv, &[], &targets, Some(ymd(2026, 12, 1)));
        assert_eq!(
            res.matched_manual_transactions,
            vec![MatchedManualTransaction {
                transaction_id: 70,
                csv_row_index: 0,
            }]
        );
        assert_eq!(
            res.new_csv_transactions,
            vec![NewCsvTransaction {
                csv_row_index: 1,
                status: TransactionStatus::NeedsReview,
                review_reason: Some(ReviewReason::CsvOnly),
            }]
        );
        assert_eq!(res.unmatched_provisional_ids, vec![73]);
    }

    #[test]
    fn does_not_match_different_dates_when_tolerance_is_zero() {
        assert_eq!(MATCH_DATE_TOLERANCE_DAYS, 0);
        let csv = vec![csv_row(0, ymd(2026, 12, 10), 1_000, "サンプル店")];
        let targets = vec![target(
            1,
            MatchTargetKind::ProvisionalEmail,
            ymd(2026, 12, 11),
            1_000,
            "サンプル店",
        )];

        let res = reconcile_card_csv(&csv, &[], &targets, Some(ymd(2026, 12, 1)));
        assert!(res.confirmed_email_matches.is_empty());
        assert_eq!(res.new_csv_transactions.len(), 1);
        // 12/11 は CSV期間 [12/10, 12/10] の外なので EMAIL_ONLY にならない
        assert!(res.unmatched_provisional_ids.is_empty());
    }
}
