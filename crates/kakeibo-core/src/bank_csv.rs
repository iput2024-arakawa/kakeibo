//! ゆうちょ銀行などの入出金明細 CSV パーサー(DB 非依存)。
//!
//! 実物のゆうちょダイレクト CSV の列名・文字コード・日付形式に合わせて直しやすくするため、
//! 列名候補を定数表(`COLUMN_CANDIDATES`)に集約している。

use chrono::NaiveDate;
use encoding_rs::SHIFT_JIS;
use unicode_normalization::UnicodeNormalization;

use crate::error::{KakeiboError, Result};

/// 判定した CSV の文字コード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedEncoding {
    Utf8,
    Utf8Bom,
    ShiftJis,
}

/// CSV 列名候補の定義表(実物に合わせてここを編集するだけで調整できる)。
///
/// 照合時には NFKC 正規化と空白除去を行うため、全角括弧・全角数字・空白の有無の揺れも吸収する。
pub struct ColumnCandidates {
    /// 取引日を表す列名の候補。
    pub date: &'static [&'static str],
    /// 入金額を表す列名の候補。
    pub deposit: &'static [&'static str],
    /// 出金額を表す列名の候補。
    pub withdrawal: &'static [&'static str],
    /// 取引内容(主)を表す列名の候補。
    pub description: &'static [&'static str],
    /// 取引内容(補足)を表す列名の候補。
    pub sub_description: &'static [&'static str],
    /// 残高を表す列名の候補。
    pub balance: &'static [&'static str],
}

/// ゆうちょ銀行の入出金明細 CSV で想定する列名候補の表。
pub const COLUMN_CANDIDATES: ColumnCandidates = ColumnCandidates {
    date: &["取引日", "日付", "年月日", "お取引日", "取扱日"],
    deposit: &[
        "受入金額",
        "受入金額(円)",
        "入金額",
        "お預り金額",
        "預入金額",
    ],
    withdrawal: &[
        "払出金額",
        "払出金額(円)",
        "出金額",
        "お引出金額",
        "引出金額",
    ],
    description: &["詳細1", "詳細１", "摘要", "お取引内容", "内容", "取扱内容"],
    sub_description: &["詳細2", "詳細２", "メモ", "備考"],
    balance: &["現在高", "現在(貯金)高", "現在貯金高", "残高", "差引残高"],
};

/// パース結果の 1 行(入出金明細)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankCsvRow {
    pub transacted_on: NaiveDate,
    pub deposit: i64,
    pub withdrawal: i64,
    pub description: String,
    pub balance: Option<i64>,
}

/// CSV 全体のパース結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBankCsv {
    pub detected_encoding: DetectedEncoding,
    pub has_balance_column: bool,
    pub rows: Vec<BankCsvRow>,
}

/// 見つかった列のインデックス対応。
#[derive(Debug, Clone, Copy, Default)]
struct ColumnMapping {
    date: Option<usize>,
    deposit: Option<usize>,
    withdrawal: Option<usize>,
    description: Option<usize>,
    sub_description: Option<usize>,
    balance: Option<usize>,
}

impl ColumnMapping {
    fn has_required(&self) -> bool {
        self.date.is_some() && (self.deposit.is_some() || self.withdrawal.is_some())
    }

    fn matched_count(&self) -> usize {
        [
            self.date,
            self.deposit,
            self.withdrawal,
            self.description,
            self.sub_description,
            self.balance,
        ]
        .into_iter()
        .flatten()
        .count()
    }
}

/// UTF-8 (BOM あり/なし) または Shift_JIS (Windows-31J) を自動判定して文字列にデコードする。
pub fn decode_bank_csv_bytes(bytes: &[u8]) -> Result<(String, DetectedEncoding)> {
    if bytes.is_empty() {
        return Err(KakeiboError::Validation(
            "CSV ファイルが空です。".to_string(),
        ));
    }

    // 1. UTF-8 BOM つき
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(text) = std::str::from_utf8(rest) {
            return Ok((text.to_string(), DetectedEncoding::Utf8Bom));
        }
    }

    // 2. UTF-8 (BOM なし)
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_string(), DetectedEncoding::Utf8));
    }

    // 3. Shift_JIS (Windows-31J)
    let (decoded, _, had_errors) = SHIFT_JIS.decode(bytes);
    if had_errors {
        return Err(KakeiboError::Validation(
            "ファイルの文字コードを読み取れませんでした(UTF-8 または Shift_JIS の CSV ファイルを選んでください)。"
                .to_string(),
        ));
    }

    Ok((decoded.into_owned(), DetectedEncoding::ShiftJis))
}

/// 列名比較用に正規化する(NFKC 正規化 + すべての空白を除去 + 小文字化)。
fn normalize_header_label(raw: &str) -> String {
    raw.nfkc()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// 候補配列に一致するか確認する。
fn matches_any_candidate(normalized_cell: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|candidate| normalize_header_label(candidate) == normalized_cell)
}

/// 1 行から列マッピングを試みる。
fn map_header_row(record: &csv::StringRecord) -> ColumnMapping {
    let mut mapping = ColumnMapping::default();

    for (idx, cell) in record.iter().enumerate() {
        let normalized = normalize_header_label(cell);
        if normalized.is_empty() {
            continue;
        }
        if mapping.date.is_none() && matches_any_candidate(&normalized, COLUMN_CANDIDATES.date) {
            mapping.date = Some(idx);
        } else if mapping.deposit.is_none()
            && matches_any_candidate(&normalized, COLUMN_CANDIDATES.deposit)
        {
            mapping.deposit = Some(idx);
        } else if mapping.withdrawal.is_none()
            && matches_any_candidate(&normalized, COLUMN_CANDIDATES.withdrawal)
        {
            mapping.withdrawal = Some(idx);
        } else if mapping.description.is_none()
            && matches_any_candidate(&normalized, COLUMN_CANDIDATES.description)
        {
            mapping.description = Some(idx);
        } else if mapping.sub_description.is_none()
            && matches_any_candidate(&normalized, COLUMN_CANDIDATES.sub_description)
        {
            mapping.sub_description = Some(idx);
        } else if mapping.balance.is_none()
            && matches_any_candidate(&normalized, COLUMN_CANDIDATES.balance)
        {
            mapping.balance = Some(idx);
        }
    }

    mapping
}

/// エラー表示用に、ヘッダー候補行から列名らしき項目だけを安全に抽出する(明細データ値を避ける)。
fn collect_safe_header_names(record: &csv::StringRecord) -> Vec<String> {
    record
        .iter()
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .filter(|cell| {
            // 数値・日付・金額らしい文字列はエラーに含めない
            let nfkc: String = cell.nfkc().collect();
            let has_digit_only = nfkc
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '/' | '-' | '.' | ',' | '¥' | '￥'));
            !has_digit_only && cell.chars().count() <= 24
        })
        .map(|cell| cell.to_string())
        .collect()
}

/// 日付文字列を `NaiveDate` に変換する。
///
/// 対応形式:
/// - `YYYY/MM/DD`, `YYYY/M/D`
/// - `YYYY-MM-DD`, `YYYY-M-D`
/// - `YYYY.MM.DD`, `YYYY年M月D日`
/// - `YYYYMMDD`
/// - 和暦: `R08.12.22`, `R8/12/22`, `R08-12-22`, `令和8年12月22日`, `令和元年5月1日`, `H31.4.30`, `平成31年4月30日`
pub fn parse_bank_date(raw: &str) -> Result<NaiveDate> {
    let nfkc: String = raw.nfkc().collect();
    let s = nfkc.trim();
    if s.is_empty() {
        return Err(KakeiboError::Validation(
            "日付が空欄の行があります。".to_string(),
        ));
    }

    // 1. YYYYMMDD (8桁数字)
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        let year: i32 = s[0..4].parse().map_err(|_| invalid_date_error())?;
        let month: u32 = s[4..6].parse().map_err(|_| invalid_date_error())?;
        let day: u32 = s[6..8].parse().map_err(|_| invalid_date_error())?;
        return NaiveDate::from_ymd_opt(year, month, day).ok_or_else(invalid_date_error);
    }

    // 2. 和暦(令和・平成)
    if let Some(date) = try_parse_japanese_era_date(s)? {
        return Ok(date);
    }

    // 3. 西暦の区切り形式 (YYYY/M/D, YYYY-M-D, YYYY.M.D, YYYY年M月D日)
    let normalized = s.replace(['年', '月', '-', '.'], "/").replace('日', "");
    let parts: Vec<&str> = normalized.split('/').collect();
    if parts.len() == 3 && parts.iter().all(|p| !p.is_empty()) {
        let year: i32 = parts[0].trim().parse().map_err(|_| invalid_date_error())?;
        let month: u32 = parts[1].trim().parse().map_err(|_| invalid_date_error())?;
        let day: u32 = parts[2].trim().parse().map_err(|_| invalid_date_error())?;
        if (1900..=2199).contains(&year) {
            return NaiveDate::from_ymd_opt(year, month, day).ok_or_else(invalid_date_error);
        }
    }

    Err(invalid_date_error())
}

fn invalid_date_error() -> KakeiboError {
    KakeiboError::Validation("CSV に読み取れない日付形式の行が含まれています。".to_string())
}

/// 和暦(令和・平成)の日付文字列を解析する。和暦の接頭辞を持たない場合は `Ok(None)` を返す。
fn try_parse_japanese_era_date(s: &str) -> Result<Option<NaiveDate>> {
    let (base_year, rest) = if let Some(r) = s.strip_prefix("令和") {
        (2018_i32, r)
    } else if let Some(r) = s.strip_prefix('R').or_else(|| s.strip_prefix('r')) {
        (2018_i32, r)
    } else if let Some(r) = s.strip_prefix("平成") {
        (1988_i32, r)
    } else if let Some(r) = s.strip_prefix('H').or_else(|| s.strip_prefix('h')) {
        (1988_i32, r)
    } else {
        return Ok(None);
    };

    let normalized = rest
        .trim()
        .replace(['年', '月', '/', '-'], ".")
        .replace('日', "");

    let parts: Vec<&str> = normalized.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.trim().is_empty()) {
        return Err(invalid_date_error());
    }

    let era_year_str = parts[0].trim();
    let era_year: i32 = if era_year_str == "元" {
        1
    } else {
        era_year_str.parse().map_err(|_| invalid_date_error())?
    };
    if era_year <= 0 || era_year > 99 {
        return Err(invalid_date_error());
    }

    let month: u32 = parts[1].trim().parse().map_err(|_| invalid_date_error())?;
    let day: u32 = parts[2].trim().parse().map_err(|_| invalid_date_error())?;

    let year = base_year + era_year;
    let date = NaiveDate::from_ymd_opt(year, month, day).ok_or_else(invalid_date_error)?;
    Ok(Some(date))
}

/// 金額文字列(カンマ・「円」・円記号・空欄を許容)を `Option<i64>` に変換する。
fn parse_optional_signed_yen(raw: &str) -> Result<Option<i64>> {
    let nfkc: String = raw.nfkc().collect();
    let trimmed = nfkc.trim();
    if trimmed.is_empty() || matches!(trimmed, "-" | "―" | "ー" | "−") {
        return Ok(None);
    }

    let cleaned = trimmed
        .replace([',', '円', '¥', '￥', ' '], "")
        .replace('−', "-");

    if cleaned.is_empty() {
        return Ok(None);
    }

    let parsed: i64 = cleaned.parse().map_err(|_| {
        KakeiboError::Validation("CSV に読み取れない金額が含まれています。".to_string())
    })?;
    Ok(Some(parsed))
}

/// 入金額・出金額(空欄は 0、負数はエラー)を解釈する。
fn parse_non_negative_amount(raw: &str) -> Result<i64> {
    match parse_optional_signed_yen(raw)? {
        None => Ok(0),
        Some(v) if v >= 0 => Ok(v),
        Some(_) => Err(KakeiboError::Validation(
            "CSV の入金額・出金額にマイナスの値が含まれています。".to_string(),
        )),
    }
}

/// 行がすべて空セルかどうかを判定する。
fn is_blank_record(record: &csv::StringRecord) -> bool {
    record.iter().all(|cell| cell.trim().is_empty())
}

/// 末尾の合計行など、明細行でない集計行かどうかを判定する。
fn is_summary_label(raw: &str) -> bool {
    let normalized = normalize_header_label(raw);
    matches!(
        normalized.as_str(),
        "合計" | "小計" | "計" | "受入合計" | "払出合計" | "総合計"
    )
}

/// 銀行 CSV のバイト列を読み取り、入出金行の一覧を返す。
pub fn parse_bank_csv(bytes: &[u8]) -> Result<ParsedBankCsv> {
    let (text, detected_encoding) = decode_bank_csv_bytes(bytes)?;

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut records: Vec<csv::StringRecord> = Vec::new();
    for result in reader.records() {
        let record = result.map_err(|_| {
            KakeiboError::Validation(
                "CSV の形式が正しくありません(カンマ区切り・引用符を確認してください)。"
                    .to_string(),
            )
        })?;
        records.push(record);
    }

    if records.is_empty() {
        return Err(KakeiboError::Validation(
            "CSV ファイルにデータがありません。".to_string(),
        ));
    }

    // ヘッダー行を探索する
    let mut header_index: Option<usize> = None;
    let mut mapping = ColumnMapping::default();
    let mut best_partial: Option<(usize, ColumnMapping)> = None;

    for (idx, record) in records.iter().enumerate() {
        if is_blank_record(record) {
            continue;
        }
        let candidate = map_header_row(record);
        if candidate.has_required() {
            header_index = Some(idx);
            mapping = candidate;
            break;
        }
        let score = candidate.matched_count();
        if score > 0 {
            let replace = match best_partial {
                Some((_, prev)) => score > prev.matched_count(),
                None => true,
            };
            if replace {
                best_partial = Some((idx, candidate));
            }
        }
    }

    let Some(header_idx) = header_index else {
        return Err(build_missing_header_error(&records, best_partial));
    };

    let date_idx = mapping
        .date
        .ok_or_else(|| KakeiboError::Validation("日付の列が見つかりませんでした。".to_string()))?;
    let has_balance_column = mapping.balance.is_some();

    let mut rows = Vec::new();
    for (offset, record) in records.iter().skip(header_idx + 1).enumerate() {
        if is_blank_record(record) {
            continue;
        }

        let line_no = header_idx + 2 + offset;
        let date_raw = record.get(date_idx).unwrap_or("").trim();
        let deposit_raw = mapping
            .deposit
            .and_then(|idx| record.get(idx))
            .unwrap_or("")
            .trim();
        let withdrawal_raw = mapping
            .withdrawal
            .and_then(|idx| record.get(idx))
            .unwrap_or("")
            .trim();

        // 日付が空欄、または合計行ラベルの場合はスキップ
        if date_raw.is_empty() || is_summary_label(date_raw) {
            continue;
        }

        let transacted_on = parse_bank_date(date_raw).map_err(|_| {
            KakeiboError::Validation(format!(
                "CSV の {line_no} 行目の日付を読み取れませんでした。"
            ))
        })?;

        let deposit = parse_non_negative_amount(deposit_raw).map_err(|_| {
            KakeiboError::Validation(format!(
                "CSV の {line_no} 行目の入金額を読み取れませんでした。"
            ))
        })?;
        let withdrawal = parse_non_negative_amount(withdrawal_raw).map_err(|_| {
            KakeiboError::Validation(format!(
                "CSV の {line_no} 行目の出金額を読み取れませんでした。"
            ))
        })?;

        // 入金・出金が両方 0 の行(繰越や注記など)はスキップ
        if deposit == 0 && withdrawal == 0 {
            continue;
        }
        if deposit > 0 && withdrawal > 0 {
            return Err(KakeiboError::Validation(format!(
                "CSV の {line_no} 行目に入金額と出金額の両方が入っています。"
            )));
        }

        let main_desc = mapping
            .description
            .and_then(|idx| record.get(idx))
            .unwrap_or("")
            .trim();
        let sub_desc = mapping
            .sub_description
            .and_then(|idx| record.get(idx))
            .unwrap_or("")
            .trim();

        let description = match (main_desc.is_empty(), sub_desc.is_empty()) {
            (false, false) => format!("{main_desc} {sub_desc}"),
            (false, true) => main_desc.to_string(),
            (true, false) => sub_desc.to_string(),
            (true, true) => String::new(),
        };

        let balance = match mapping.balance {
            Some(idx) => {
                let raw = record.get(idx).unwrap_or("");
                parse_optional_signed_yen(raw).map_err(|_| {
                    KakeiboError::Validation(format!(
                        "CSV の {line_no} 行目の残高を読み取れませんでした。"
                    ))
                })?
            }
            None => None,
        };

        rows.push(BankCsvRow {
            transacted_on,
            deposit,
            withdrawal,
            description,
            balance,
        });
    }

    Ok(ParsedBankCsv {
        detected_encoding,
        has_balance_column,
        rows,
    })
}

/// ヘッダー行や必須列が見つからない場合のエラーメッセージを作る(明細の中身は出さない)。
fn build_missing_header_error(
    records: &[csv::StringRecord],
    best_partial: Option<(usize, ColumnMapping)>,
) -> KakeiboError {
    if let Some((idx, partial)) = best_partial {
        let mut missing = Vec::new();
        if partial.date.is_none() {
            missing.push("日付");
        }
        if partial.deposit.is_none() && partial.withdrawal.is_none() {
            missing.push("入金額または出金額");
        }
        let found_names = collect_safe_header_names(&records[idx]);
        if found_names.is_empty() {
            return KakeiboError::Validation(format!(
                "CSV に必須の列({})が見つかりませんでした。",
                missing.join("・")
            ));
        }
        return KakeiboError::Validation(format!(
            "CSV に必須の列({})が見つかりませんでした。見つかった列名: {}",
            missing.join("・"),
            found_names.join(" / ")
        ));
    }

    KakeiboError::Validation(
        "CSV のヘッダー行が見つかりませんでした(想定する列名: 取引日・受入金額・払出金額 など)。"
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[test]
    fn parses_shift_jis_yucho_expected_format_with_metadata_header() {
        // ※このサンプルはゆうちょダイレクトの入出金明細 CSV の想定形式です(実物確認前・すべて架空データ)。
        let csv_utf8 = "\
照会期間,2026/12/01～2026/12/31\r\n\
\r\n\
取引日,受入金額（円）,払出金額（円）,詳細１,詳細２,現在（貯金）高\r\n\
2026/12/25,\"250,000\",,ｷﾕｳﾖ,ｻﾝﾌﾟﾙｼﾖｳｼﾞ,\"450,000\"\r\n\
2026/12/28,,\"35,000円\",ｼﾞﾄﾞｳﾊﾗｲｺﾐ,ｶｰﾄﾞﾋｷｵﾄｼ,\"415,000円\"\r\n\
合計,\"250,000\",\"35,000\",,,\r\n";

        let (sjis_bytes, _, had_errors) = SHIFT_JIS.encode(csv_utf8);
        assert!(!had_errors);

        let parsed = parse_bank_csv(&sjis_bytes).expect("Shift_JIS CSV を解析できること");
        assert_eq!(parsed.detected_encoding, DetectedEncoding::ShiftJis);
        assert!(parsed.has_balance_column);
        assert_eq!(parsed.rows.len(), 2);

        assert_eq!(parsed.rows[0].transacted_on, ymd(2026, 12, 25));
        assert_eq!(parsed.rows[0].deposit, 250_000);
        assert_eq!(parsed.rows[0].withdrawal, 0);
        assert_eq!(parsed.rows[0].description, "ｷﾕｳﾖ ｻﾝﾌﾟﾙｼﾖｳｼﾞ");
        assert_eq!(parsed.rows[0].balance, Some(450_000));

        assert_eq!(parsed.rows[1].transacted_on, ymd(2026, 12, 28));
        assert_eq!(parsed.rows[1].deposit, 0);
        assert_eq!(parsed.rows[1].withdrawal, 35_000);
        assert_eq!(parsed.rows[1].description, "ｼﾞﾄﾞｳﾊﾗｲｺﾐ ｶｰﾄﾞﾋｷｵﾄｼ");
        assert_eq!(parsed.rows[1].balance, Some(415_000));
    }

    #[test]
    fn parses_utf8_with_and_without_bom_and_various_date_formats() {
        // ※想定形式の架空データ(UTF-8 BOM あり・和暦/YYYYMMDD/YYYY-MM-DD 混在・残高列なし)
        let body = "\
日付,入金額,出金額,摘要\n\
R08.12.22,12000,,フリコミ サンプル\n\
20261224,,3500,ヒキオトシ\n\
2026-12-25,240000,,キュウヨ\n\
令和8年12月26日,5000,,ボーナス\n";

        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(body.as_bytes());

        let parsed_bom = parse_bank_csv(&with_bom).expect("UTF-8 BOM を読めること");
        assert_eq!(parsed_bom.detected_encoding, DetectedEncoding::Utf8Bom);
        assert!(!parsed_bom.has_balance_column);
        assert_eq!(parsed_bom.rows.len(), 4);
        assert_eq!(parsed_bom.rows[0].transacted_on, ymd(2026, 12, 22));
        assert_eq!(parsed_bom.rows[1].transacted_on, ymd(2026, 12, 24));
        assert_eq!(parsed_bom.rows[2].transacted_on, ymd(2026, 12, 25));
        assert_eq!(parsed_bom.rows[3].transacted_on, ymd(2026, 12, 26));
        assert_eq!(parsed_bom.rows[0].balance, None);

        let parsed_no_bom = parse_bank_csv(body.as_bytes()).expect("UTF-8 BOM なしを読めること");
        assert_eq!(parsed_no_bom.detected_encoding, DetectedEncoding::Utf8);
        assert_eq!(parsed_no_bom.rows, parsed_bom.rows);
    }

    #[test]
    fn parses_japanese_era_dates_including_gannen_and_fullwidth() {
        assert_eq!(parse_bank_date("R08.12.22").unwrap(), ymd(2026, 12, 22));
        assert_eq!(parse_bank_date("R8/1/5").unwrap(), ymd(2026, 1, 5));
        assert_eq!(
            parse_bank_date("Ｒ０８．１２．２２").unwrap(),
            ymd(2026, 12, 22)
        );
        assert_eq!(parse_bank_date("令和元年5月1日").unwrap(), ymd(2019, 5, 1));
        assert_eq!(parse_bank_date("H31.04.30").unwrap(), ymd(2019, 4, 30));
        assert_eq!(parse_bank_date("20261222").unwrap(), ymd(2026, 12, 22));
        assert_eq!(parse_bank_date("2026-12-22").unwrap(), ymd(2026, 12, 22));
        assert_eq!(parse_bank_date("2026/12/22").unwrap(), ymd(2026, 12, 22));
    }

    #[test]
    fn reports_found_column_names_without_leaking_row_values_when_required_columns_missing() {
        // 日付はあるが入金額・出金額の列がない CSV(架空データ)
        let missing_amount_csv = "\
取引日,お取引内容,メモ\n\
2026/12/25,秘密の会社名,999999\n";

        let err = parse_bank_csv(missing_amount_csv.as_bytes())
            .expect_err("入出金額列がない場合はエラー");
        let msg = err.user_message();
        assert!(msg.contains("入金額または出金額"), "msg={msg}");
        assert!(msg.contains("取引日"), "msg={msg}");
        assert!(msg.contains("お取引内容"), "msg={msg}");
        assert!(!msg.contains("秘密の会社名"), "明細の中身を含めないこと");
        assert!(!msg.contains("999999"), "明細の中身を含めないこと");

        // ヘッダー行が全く見つからない CSV
        let no_header_csv = "2026/12/25,250000,秘密の振込元\n";
        let err = parse_bank_csv(no_header_csv.as_bytes()).expect_err("ヘッダーなしはエラー");
        let msg = err.user_message();
        assert!(
            msg.contains("ヘッダー行が見つかりませんでした"),
            "msg={msg}"
        );
        assert!(!msg.contains("秘密の振込元"), "明細の中身を含めないこと");
    }
}
