//! カード会社ごとの利用明細 CSV パーサー(DB 非依存)。
//!
//! どのカード会社の CSV も実物の列名・文字コード・書き方は未確認のため、
//! 会社ごとの読み取りを `CardCsvReader` トレイトで分離し、
//! 列名候補の表を会社ごとに 1 か所へ集約している。

use chrono::NaiveDate;
use unicode_normalization::UnicodeNormalization;

use crate::bank_csv::{decode_bank_csv_bytes, parse_bank_date, DetectedEncoding};
use crate::card::CardIssuer;
use crate::error::{KakeiboError, Result};
use crate::expense::MAX_SHOP_NAME_LEN;

/// カード明細 CSV の 1 行(金額 > 0 の有効な利用明細)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardCsvRow {
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    /// CSV ファイル上の 1 始まり行番号。
    pub raw_line_no: usize,
}

/// 個別リーダーの読み取り結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardCsvReadOutput {
    pub rows: Vec<CardCsvRow>,
    /// 利用日・店名・金額の 3 つが揃わない行(合計行・注記行など)の件数。
    pub skipped_row_count: usize,
    /// 金額が 0 円以下(返金・調整など)のため取り込まなかった行数。
    pub non_positive_row_count: usize,
}

/// カード明細 CSV 全体のパース結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCardCsv {
    pub issuer: CardIssuer,
    pub detected_encoding: DetectedEncoding,
    pub rows: Vec<CardCsvRow>,
    pub skipped_row_count: usize,
    pub non_positive_row_count: usize,
}

/// カード会社ごとの列名候補テーブル。
pub struct CardColumnCandidates {
    /// 利用日を表す列名の候補(先頭ほど優先)。
    pub date: &'static [&'static str],
    /// 店名を表す列名の候補(先頭ほど優先)。
    pub shop: &'static [&'static str],
    /// 金額を表す列名の候補(先頭ほど優先)。
    pub amount: &'static [&'static str],
}

/// 楽天カード(e-NAVI)の明細 CSV で想定する列名候補(実物未確認)。
///
/// 想定列: 利用日 / 利用店名・商品名 / 利用者 / 支払方法 / 利用金額 / 支払手数料 / 支払総額
pub const RAKUTEN_COLUMNS: CardColumnCandidates = CardColumnCandidates {
    date: &["利用日"],
    shop: &["利用店名・商品名", "利用店名", "ご利用店名・商品名"],
    amount: &["利用金額", "利用金額(円)", "支払総額"],
};

/// 三井住友カード(Vpass / Amazon Mastercard)の明細 CSV で想定する列名候補(実物未確認)。
///
/// ヘッダーあり形式では「ご利用日」「ご利用店名」「ご利用金額」を想定し、
/// ヘッダーなし形式(1行目にカード名・会員名がある形式を含む)では列0=日付・列1=店名・列2=金額を推定する。
pub const VPASS_COLUMNS: CardColumnCandidates = CardColumnCandidates {
    date: &["ご利用日", "利用日"],
    shop: &["ご利用店名"],
    amount: &[
        "ご利用金額",
        "ご利用金額(円)",
        "お支払金額",
        "お支払金額(円)",
    ],
};

/// JCB(MyJCB)の明細 CSV で想定する列名候補(実物未確認)。
///
/// 想定列: ご利用日 / ご利用先など / ご利用金額(円) / 支払区分
pub const JCB_COLUMNS: CardColumnCandidates = CardColumnCandidates {
    date: &["ご利用日", "利用日"],
    shop: &["ご利用先など", "ご利用先", "加盟店名"],
    amount: &[
        "ご利用金額(円)",
        "ご利用金額",
        "お支払金額(円)",
        "お支払金額",
    ],
};

/// 銀行 CSV と見分けるための除外ヘッダー候補(Vpass ヘッダーなし誤判定防止用)。
const BANK_HEADER_HINTS: &[&str] = &[
    "取引日",
    "受入金額",
    "受入金額(円)",
    "払出金額",
    "払出金額(円)",
    "お預り金額",
    "お引出金額",
    "入金額",
    "出金額",
];

/// カード会社ごとの明細 CSV リーダーのトレイト。
///
/// 新しいカード会社を追加するときは、このトレイトを実装して `all_readers()` に加える。
pub trait CardCsvReader: Send + Sync {
    /// 対応するカード会社を返す。
    fn issuer(&self) -> CardIssuer;

    /// ヘッダー行のセル配列がこのカード会社の形式に一致するか判定する。
    fn supports(&self, header: &[String]) -> bool;

    /// ヘッダー行が見つからない場合に、レコード列からこのカード会社の形式と推定できるか判定する。
    fn supports_headerless(&self, _records: &[csv::StringRecord]) -> bool {
        false
    }

    /// CSV レコード列から明細行を読み取る。
    ///
    /// `header_index` は `supports()` が一致したヘッダー行の 0 始まりインデックス。
    /// ヘッダーなし形式の場合は `None`。
    fn read(
        &self,
        records: &[csv::StringRecord],
        header_index: Option<usize>,
    ) -> Result<CardCsvReadOutput>;
}

/// 楽天カード(e-NAVI)用 CSV リーダー。
pub struct RakutenCsvReader;

/// 三井住友カード(Vpass / Amazon Mastercard)用 CSV リーダー。
pub struct VpassCsvReader;

/// JCB(MyJCB)用 CSV リーダー。
pub struct JcbCsvReader;

/// ペイディ用 CSV リーダー(枠のみ。現時点では未対応エラーを返す)。
pub struct PaidyCsvReader;

/// 登録済みの全カード会社リーダーを判定順で返す。
pub fn all_readers() -> Vec<Box<dyn CardCsvReader>> {
    vec![
        Box::new(RakutenCsvReader),
        Box::new(VpassCsvReader),
        Box::new(JcbCsvReader),
        Box::new(PaidyCsvReader),
    ]
}

/// 列名比較用に正規化する(NFKC 正規化 + すべての空白を除去 + 小文字化)。
fn normalize_label(raw: &str) -> String {
    raw.nfkc()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// 候補配列の先頭から優先して、ヘッダー内で一致する最初の列インデックスを返す。
fn find_preferred_column(header: &[String], candidates: &[&str]) -> Option<usize> {
    let normalized_header: Vec<String> = header.iter().map(|h| normalize_label(h)).collect();
    for candidate in candidates {
        let target = normalize_label(candidate);
        if let Some(pos) = normalized_header.iter().position(|cell| cell == &target) {
            return Some(pos);
        }
    }
    None
}

/// 必須 3 列(利用日・店名・金額)のインデックス対応。
#[derive(Debug, Clone, Copy)]
struct CardColumnIndices {
    date: usize,
    shop: usize,
    amount: usize,
}

fn resolve_columns(
    header: &[String],
    candidates: &CardColumnCandidates,
) -> Option<CardColumnIndices> {
    let date = find_preferred_column(header, candidates.date)?;
    let shop = find_preferred_column(header, candidates.shop)?;
    let amount = find_preferred_column(header, candidates.amount)?;
    if date == shop || date == amount || shop == amount {
        return None;
    }
    Some(CardColumnIndices { date, shop, amount })
}

fn record_to_strings(record: &csv::StringRecord) -> Vec<String> {
    record.iter().map(|s| s.to_string()).collect()
}

fn is_blank_record(record: &csv::StringRecord) -> bool {
    record.iter().all(|cell| cell.trim().is_empty())
}

/// 合計行や注記行の先頭ラベルらしき文字列か判定する。
fn is_summary_or_note_label(raw: &str) -> bool {
    let normalized = normalize_label(raw);
    if normalized.is_empty() {
        return false;
    }
    matches!(
        normalized.as_str(),
        "合計" | "小計" | "計" | "総合計" | "お支払合計" | "ご利用合計" | "利用合計" | "請求合計"
    ) || normalized.starts_with("※")
        || normalized.starts_with('*')
}

/// 金額文字列(カンマ・円・円記号・符号を許容)を符号付き整数に変換する。
fn parse_signed_yen(raw: &str) -> Option<i64> {
    let nfkc: String = raw.nfkc().collect();
    let trimmed = nfkc.trim();
    if trimmed.is_empty() || matches!(trimmed, "-" | "―" | "ー" | "−") {
        return None;
    }

    let cleaned = trimmed
        .replace([',', '円', '¥', '￥', ' '], "")
        .replace('−', "-");
    if cleaned.is_empty() {
        return None;
    }

    cleaned.parse::<i64>().ok()
}

/// 店名文字列を整形する(トリム・最大文字数に丸める)。
fn clean_shop_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(MAX_SHOP_NAME_LEN).collect();
    Some(truncated)
}

/// 列インデックス指定でレコード群からカード明細を読み取る共通処理。
///
/// - 空行は読み飛ばす(件数に含めない)
/// - 合計行・注記行・「利用日・店名・金額」の 3 つが揃わない行は読み飛ばし、`skipped_row_count` を増やす
/// - 3 つが揃い金額が 0 円以下(返金など)の行は取り込まず、`non_positive_row_count` を増やす
fn read_rows_by_columns(
    records: &[csv::StringRecord],
    start_index: usize,
    columns: CardColumnIndices,
) -> CardCsvReadOutput {
    let mut rows = Vec::new();
    let mut skipped_row_count = 0usize;
    let mut non_positive_row_count = 0usize;

    for (offset, record) in records.iter().skip(start_index).enumerate() {
        if is_blank_record(record) {
            continue;
        }

        let raw_line_no = record
            .position()
            .and_then(|pos| usize::try_from(pos.line()).ok())
            .unwrap_or(start_index + offset + 1);
        let date_raw = record.get(columns.date).unwrap_or("").trim();
        let shop_raw = record.get(columns.shop).unwrap_or("").trim();
        let amount_raw = record.get(columns.amount).unwrap_or("").trim();

        if is_summary_or_note_label(date_raw) || is_summary_or_note_label(shop_raw) {
            skipped_row_count += 1;
            continue;
        }

        let Ok(used_on) = parse_bank_date(date_raw) else {
            skipped_row_count += 1;
            continue;
        };

        let Some(shop_name) = clean_shop_name(shop_raw) else {
            skipped_row_count += 1;
            continue;
        };

        let Some(amount) = parse_signed_yen(amount_raw) else {
            skipped_row_count += 1;
            continue;
        };

        if amount <= 0 {
            non_positive_row_count += 1;
            continue;
        }

        rows.push(CardCsvRow {
            used_on,
            amount,
            shop_name,
            raw_line_no,
        });
    }

    CardCsvReadOutput {
        rows,
        skipped_row_count,
        non_positive_row_count,
    }
}

impl CardCsvReader for RakutenCsvReader {
    fn issuer(&self) -> CardIssuer {
        CardIssuer::Rakuten
    }

    fn supports(&self, header: &[String]) -> bool {
        resolve_columns(header, &RAKUTEN_COLUMNS).is_some()
    }

    fn read(
        &self,
        records: &[csv::StringRecord],
        header_index: Option<usize>,
    ) -> Result<CardCsvReadOutput> {
        let idx = header_index.ok_or_else(|| {
            KakeiboError::Validation("楽天カード CSV のヘッダー行が見つかりませんでした。".into())
        })?;
        let header = record_to_strings(&records[idx]);
        let columns = resolve_columns(&header, &RAKUTEN_COLUMNS).ok_or_else(|| {
            KakeiboError::Validation(
                "楽天カード CSV の必須列(利用日・利用店名・利用金額)が揃っていません。".into(),
            )
        })?;
        Ok(read_rows_by_columns(records, idx + 1, columns))
    }
}

/// セル文字列が純粋な数値・金額・日付のみでない(店名らしい文字列)か確認する。
fn looks_like_shop_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let nfkc: String = trimmed.nfkc().collect();
    let only_numeric_symbols = nfkc.chars().all(|c| {
        c.is_ascii_digit() || matches!(c, '/' | '-' | '.' | ',' | '¥' | '￥' | '円' | ' ')
    });
    !only_numeric_symbols
}

impl CardCsvReader for VpassCsvReader {
    fn issuer(&self) -> CardIssuer {
        CardIssuer::AmazonMastercard
    }

    fn supports(&self, header: &[String]) -> bool {
        resolve_columns(header, &VPASS_COLUMNS).is_some()
    }

    fn supports_headerless(&self, records: &[csv::StringRecord]) -> bool {
        // 銀行 CSV らしいヘッダーが含まれている場合は誤判定を避けて対象外とする
        for record in records.iter().take(15) {
            for cell in record.iter() {
                let norm = normalize_label(cell);
                if BANK_HEADER_HINTS
                    .iter()
                    .any(|hint| normalize_label(hint) == norm)
                {
                    return false;
                }
            }
        }

        // 「列0=日付・列1=店名・列2=金額」の並びを満たす行が 1 件以上あれば Vpass 形式と推定する
        let mut valid_data_rows = 0usize;
        for record in records {
            if is_blank_record(record) || record.len() < 3 {
                continue;
            }
            let c0 = record.get(0).unwrap_or("").trim();
            let c1 = record.get(1).unwrap_or("").trim();
            let c2 = record.get(2).unwrap_or("").trim();
            if parse_bank_date(c0).is_ok()
                && looks_like_shop_name(c1)
                && parse_signed_yen(c2).is_some()
            {
                valid_data_rows += 1;
            }
        }

        valid_data_rows > 0
    }

    fn read(
        &self,
        records: &[csv::StringRecord],
        header_index: Option<usize>,
    ) -> Result<CardCsvReadOutput> {
        match header_index {
            Some(idx) => {
                let header = record_to_strings(&records[idx]);
                let columns = resolve_columns(&header, &VPASS_COLUMNS).ok_or_else(|| {
                    KakeiboError::Validation(
                        "三井住友カード(Vpass) CSV の必須列が見つかりませんでした。".into(),
                    )
                })?;
                Ok(read_rows_by_columns(records, idx + 1, columns))
            }
            None => {
                // ヘッダーなし形式は「列0=利用日・列1=店名・列2=金額」として読み取る
                let columns = CardColumnIndices {
                    date: 0,
                    shop: 1,
                    amount: 2,
                };
                Ok(read_rows_by_columns(records, 0, columns))
            }
        }
    }
}

impl CardCsvReader for JcbCsvReader {
    fn issuer(&self) -> CardIssuer {
        CardIssuer::Jcb
    }

    fn supports(&self, header: &[String]) -> bool {
        resolve_columns(header, &JCB_COLUMNS).is_some()
    }

    fn read(
        &self,
        records: &[csv::StringRecord],
        header_index: Option<usize>,
    ) -> Result<CardCsvReadOutput> {
        let idx = header_index.ok_or_else(|| {
            KakeiboError::Validation("JCB CSV のヘッダー行が見つかりませんでした。".into())
        })?;
        let header = record_to_strings(&records[idx]);
        let columns = resolve_columns(&header, &JCB_COLUMNS).ok_or_else(|| {
            KakeiboError::Validation(
                "JCB CSV の必須列(ご利用日・ご利用先など・ご利用金額)が揃っていません。".into(),
            )
        })?;
        Ok(read_rows_by_columns(records, idx + 1, columns))
    }
}

impl CardCsvReader for PaidyCsvReader {
    fn issuer(&self) -> CardIssuer {
        CardIssuer::Paidy
    }

    fn supports(&self, header: &[String]) -> bool {
        header.iter().any(|cell| {
            let norm = normalize_label(cell);
            norm.contains("ペイディ") || norm.contains("paidy")
        })
    }

    fn read(
        &self,
        _records: &[csv::StringRecord],
        _header_index: Option<usize>,
    ) -> Result<CardCsvReadOutput> {
        Err(KakeiboError::Validation(
            "ペイディの明細 CSV 取り込みは未対応です。".to_string(),
        ))
    }
}

/// CSV バイト列をデコードしてレコード一覧へ展開する。
fn decode_and_split_records(bytes: &[u8]) -> Result<(Vec<csv::StringRecord>, DetectedEncoding)> {
    let (text, detected_encoding) = decode_bank_csv_bytes(bytes)?;
    // 改行コードを LF に統一して csv クレートの行番号追跡を OS に依らず安定させる
    let normalized_text = text.replace("\r\n", "\n").replace('\r', "\n");

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(normalized_text.as_bytes());

    let mut records = Vec::new();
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

    Ok((records, detected_encoding))
}

/// ヘッダー行の一致だけでカード会社を判定してパースする。
///
/// 該当するカード会社ヘッダーが見つからない場合は `Ok(None)` を返す。
/// ペイディなど未対応ヘッダーが一致した場合は `Err` を返す。
pub fn parse_card_csv_by_header_only(bytes: &[u8]) -> Result<Option<ParsedCardCsv>> {
    let (records, detected_encoding) = decode_and_split_records(bytes)?;
    let readers = all_readers();

    for (idx, record) in records.iter().enumerate() {
        if is_blank_record(record) {
            continue;
        }
        let header = record_to_strings(record);
        for reader in &readers {
            if reader.supports(&header) {
                let output = reader.read(&records, Some(idx))?;
                return Ok(Some(ParsedCardCsv {
                    issuer: reader.issuer(),
                    detected_encoding,
                    rows: output.rows,
                    skipped_row_count: output.skipped_row_count,
                    non_positive_row_count: output.non_positive_row_count,
                }));
            }
        }
    }

    Ok(None)
}

/// 特定の `CardCsvReader` を指定して CSV バイト列を読み取る。
pub fn parse_card_csv_with_reader(
    reader: &dyn CardCsvReader,
    bytes: &[u8],
) -> Result<ParsedCardCsv> {
    let (records, detected_encoding) = decode_and_split_records(bytes)?;

    let mut matched_header = None;
    for (idx, record) in records.iter().enumerate() {
        if is_blank_record(record) {
            continue;
        }
        let header = record_to_strings(record);
        if reader.supports(&header) {
            matched_header = Some(idx);
            break;
        }
    }

    let output = reader.read(&records, matched_header)?;
    Ok(ParsedCardCsv {
        issuer: reader.issuer(),
        detected_encoding,
        rows: output.rows,
        skipped_row_count: output.skipped_row_count,
        non_positive_row_count: output.non_positive_row_count,
    })
}

/// カード明細 CSV のバイト列から会社を自動判定し、明細行を読み取る。
///
/// 1. まず登録済み各社リーダーのヘッダー行一致(`supports`)で判定する。
/// 2. 該当しない場合は、ヘッダーなし形式の推定(`supports_headerless`、Vpass など)を試みる。
pub fn parse_card_csv(bytes: &[u8]) -> Result<ParsedCardCsv> {
    let (records, detected_encoding) = decode_and_split_records(bytes)?;
    let readers = all_readers();

    // 1. ヘッダーあり形式で探索
    for (idx, record) in records.iter().enumerate() {
        if is_blank_record(record) {
            continue;
        }
        let header = record_to_strings(record);
        for reader in &readers {
            if reader.supports(&header) {
                let output = reader.read(&records, Some(idx))?;
                return Ok(ParsedCardCsv {
                    issuer: reader.issuer(),
                    detected_encoding,
                    rows: output.rows,
                    skipped_row_count: output.skipped_row_count,
                    non_positive_row_count: output.non_positive_row_count,
                });
            }
        }
    }

    // 2. ヘッダーなし形式の推定(Vpass など)
    for reader in &readers {
        if reader.supports_headerless(&records) {
            let output = reader.read(&records, None)?;
            return Ok(ParsedCardCsv {
                issuer: reader.issuer(),
                detected_encoding,
                rows: output.rows,
                skipped_row_count: output.skipped_row_count,
                non_positive_row_count: output.non_positive_row_count,
            });
        }
    }

    Err(KakeiboError::Validation(
        "対応しているカード会社の明細 CSV と判定できませんでした(対応: 楽天カード / 三井住友 Vpass / JCB)。"
            .to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::SHIFT_JIS;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[test]
    fn parses_rakuten_expected_format_utf8_bom_with_skipped_and_refund_rows() {
        // ※このサンプルは楽天カード(e-NAVI)の明細 CSV の想定形式です(実物確認前・すべて架空データ)。
        let body = "\
利用日,利用店名・商品名,利用者,支払方法,利用金額,支払手数料,支払総額\n\
2026/12/1,スーパーサンプル,本人,1回払い,\"3,480\",0,\"3,480\"\n\
2026/12/05,テストカフェ,本人,1回払い,580円,0,580\n\
,海外利用レート補足,,,,,\n\
2026/12/08,返金テストショップ,本人,1回払い,-1200,0,-1200\n\
2026/12/09,ゼロ円テスト,本人,1回払い,0,0,0\n\
\n\
合計,,,,\"2,860\",0,\"2,860\"\n";

        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(body.as_bytes());

        let parsed = parse_card_csv(&with_bom).expect("楽天想定CSVを読めること");
        assert_eq!(parsed.issuer, CardIssuer::Rakuten);
        assert_eq!(parsed.detected_encoding, DetectedEncoding::Utf8Bom);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.skipped_row_count, 2); // 補足行 + 合計行(空行は数えない)
        assert_eq!(parsed.non_positive_row_count, 2); // -1200 と 0

        assert_eq!(parsed.rows[0].used_on, ymd(2026, 12, 1));
        assert_eq!(parsed.rows[0].shop_name, "スーパーサンプル");
        assert_eq!(parsed.rows[0].amount, 3_480);
        assert_eq!(parsed.rows[0].raw_line_no, 2);

        assert_eq!(parsed.rows[1].used_on, ymd(2026, 12, 5));
        assert_eq!(parsed.rows[1].shop_name, "テストカフェ");
        assert_eq!(parsed.rows[1].amount, 580);
        assert_eq!(parsed.rows[1].raw_line_no, 3);
    }

    #[test]
    fn parses_vpass_with_header_and_shift_jis() {
        // ※このサンプルは三井住友カード(Vpass / Amazon Mastercard)のヘッダーあり想定形式です(実物確認前・すべて架空データ)。
        let csv_utf8 = "\
ご利用日,ご利用店名,ご利用金額,支払区分,今回回数,お支払金額,備考\r\n\
2026/12/03,AMAZON.CO.JP,\"4,980\",1,1,\"4,980\",\r\n\
2026/12/12,サンプル薬局,1250円,1,1,1250,\r\n\
※注記行です,,,,,,\r\n";

        let (sjis_bytes, _, had_errors) = SHIFT_JIS.encode(csv_utf8);
        assert!(!had_errors);

        let parsed = parse_card_csv(&sjis_bytes).expect("Vpassヘッダーあり想定CSVを読めること");
        assert_eq!(parsed.issuer, CardIssuer::AmazonMastercard);
        assert_eq!(parsed.detected_encoding, DetectedEncoding::ShiftJis);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.skipped_row_count, 1);
        assert_eq!(parsed.non_positive_row_count, 0);

        assert_eq!(parsed.rows[0].used_on, ymd(2026, 12, 3));
        assert_eq!(parsed.rows[0].shop_name, "AMAZON.CO.JP");
        assert_eq!(parsed.rows[0].amount, 4_980);
    }

    #[test]
    fn parses_vpass_headerless_with_member_info_first_row() {
        // ※このサンプルは三井住友カード(Vpass)のヘッダーなし・1行目会員情報ありの想定形式です(実物確認前・すべて架空データ)。
        let csv_utf8 = "\
AmazonMastercard,1234-56**-****-****,テスト太郎様,,,,\r\n\
2026/12/04,ＡＭＡＺＯＮ．ＣＯ．ＪＰ,\"2,400\",1,1,\"2,400\",\r\n\
2026/12/10,コンビニサンプル,650,1,1,650,\r\n\
2026/12/11,返金ストア,-500,1,1,-500,\r\n\
,,,,,\"2,550\",\r\n";

        let (sjis_bytes, _, had_errors) = SHIFT_JIS.encode(csv_utf8);
        assert!(!had_errors);

        let parsed = parse_card_csv(&sjis_bytes).expect("Vpassヘッダーなし想定CSVを読めること");
        assert_eq!(parsed.issuer, CardIssuer::AmazonMastercard);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.skipped_row_count, 2); // 1行目の会員情報行 + 末尾合計行
        assert_eq!(parsed.non_positive_row_count, 1); // -500

        assert_eq!(parsed.rows[0].used_on, ymd(2026, 12, 4));
        assert_eq!(parsed.rows[0].shop_name, "ＡＭＡＺＯＮ．ＣＯ．ＪＰ");
        assert_eq!(parsed.rows[0].amount, 2_400);
        assert_eq!(parsed.rows[0].raw_line_no, 2);

        assert_eq!(parsed.rows[1].used_on, ymd(2026, 12, 10));
        assert_eq!(parsed.rows[1].shop_name, "コンビニサンプル");
        assert_eq!(parsed.rows[1].amount, 650);
        assert_eq!(parsed.rows[1].raw_line_no, 3);
    }

    #[test]
    fn parses_jcb_expected_format_with_metadata_prefix_and_fullwidth_header() {
        // ※このサンプルは JCB(MyJCB)の明細 CSV の想定形式です(実物確認前・すべて架空データ)。
        let body = "\
お支払年月,2027年1月\n\
\n\
ご利用日,ご利用先など,ご利用金額（円）,支払区分\n\
2026/12/02,テスト書店,\"1,980\",1回\n\
2026/12/15,サンプル飲食店,3200,1回\n\
2026/12/16,,1000,1回\n\
お支払合計,,\"5,180\",\n";

        let parsed = parse_card_csv(body.as_bytes()).expect("JCB想定CSVを読めること");
        assert_eq!(parsed.issuer, CardIssuer::Jcb);
        assert_eq!(parsed.detected_encoding, DetectedEncoding::Utf8);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.skipped_row_count, 2); // 店名欠落行 + 合計行
        assert_eq!(parsed.non_positive_row_count, 0);

        assert_eq!(parsed.rows[0].used_on, ymd(2026, 12, 2));
        assert_eq!(parsed.rows[0].shop_name, "テスト書店");
        assert_eq!(parsed.rows[0].amount, 1_980);
        assert_eq!(parsed.rows[0].raw_line_no, 4);
    }

    #[test]
    fn paidy_reader_returns_unsupported_error() {
        let reader = PaidyCsvReader;
        let sample = "利用日,店舗名,金額\n2026/12/01,サンプル店,1000\n";
        let err = parse_card_csv_with_reader(&reader, sample.as_bytes())
            .expect_err("ペイディは未対応エラーを返すこと");
        assert!(matches!(err, KakeiboError::Validation(_)));
        assert!(err.user_message().contains("未対応"));

        // ヘッダーに「ペイディ」を含む CSV を自動判定にかけても未対応エラーになること
        let paidy_header = "ペイディ利用日,店舗,金額\n2026/12/01,サンプル店,1000\n";
        let err2 =
            parse_card_csv(paidy_header.as_bytes()).expect_err("ペイディヘッダーも未対応エラー");
        assert!(err2.user_message().contains("未対応"));
    }

    #[test]
    fn does_not_misclassify_bank_csv_or_unrelated_csv_as_vpass_headerless() {
        // ゆうちょ銀行想定 CSV はカード CSV として誤判定しないこと
        let bank_csv = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/12/25,250000,,キュウヨ,450000\n";
        assert!(parse_card_csv(bank_csv.as_bytes()).is_err());

        // 無関係な CSV もエラーになること
        let unrelated = "名前,メモ,個数\nりんご,赤い,3\n";
        assert!(parse_card_csv(unrelated.as_bytes()).is_err());
    }
}
