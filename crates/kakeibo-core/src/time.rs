//! 日付・日時(日本時間 +09:00)の補助関数。

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};

use crate::error::{KakeiboError, Result};

/// 日本標準時(+09:00)のオフセット秒。
const JST_OFFSET_SECONDS: i32 = 9 * 3600;

/// 日本標準時(+09:00)の `FixedOffset` を返す。
pub fn jst_offset() -> FixedOffset {
    // +09:00 は有効範囲(-86400..86400)内の定数だが、unwrap を避けて安全に取得する。
    FixedOffset::east_opt(JST_OFFSET_SECONDS)
        .unwrap_or_else(|| Utc::now().fixed_offset().offset().to_owned())
}

/// 現在時刻を日本時間(+09:00)で返す。
pub fn now_jst() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&jst_offset())
}

/// `DateTime<FixedOffset>` を日本時間の RFC3339 文字列に整形する。
pub fn format_datetime(dt: DateTime<FixedOffset>) -> String {
    dt.with_timezone(&jst_offset()).to_rfc3339()
}

/// DB に保存された RFC3339 文字列を日本時間の `DateTime<FixedOffset>` に変換する。
pub fn parse_datetime_db(raw: &str) -> Result<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&jst_offset()))
        .map_err(|_| KakeiboError::DataIntegrity("日時の形式が不正です。".to_string()))
}

/// `NaiveDate` を `YYYY-MM-DD` 文字列に整形する。
pub fn format_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// DB に保存された `YYYY-MM-DD` 文字列を `NaiveDate` に変換する。
pub fn parse_date_db(raw: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| KakeiboError::DataIntegrity("日付の形式が不正です。".to_string()))
}

/// ユーザー入力の `YYYY-MM-DD` 文字列を `NaiveDate` に変換する。
pub fn parse_date_input(raw: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
        KakeiboError::Validation("日付は YYYY-MM-DD 形式で正しく入力してください。".to_string())
    })
}

/// 基準日入力を解釈する(未指定または空文字のときは日本時間の今日を返す)。
pub fn resolve_as_of_date(raw: Option<&str>) -> Result<NaiveDate> {
    match raw {
        Some(text) if !text.trim().is_empty() => parse_date_input(text),
        _ => Ok(now_jst().date_naive()),
    }
}

/// 指定した年月の開始日と終了日を返す。
pub fn month_date_range(year: i32, month: u32) -> Result<(NaiveDate, NaiveDate)> {
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(KakeiboError::Validation(
            "年月の指定が正しくありません。".to_string(),
        ));
    }

    let start = NaiveDate::from_ymd_opt(year, month, 1)
        .ok_or_else(|| KakeiboError::Validation("年月の指定が正しくありません。".to_string()))?;

    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let next_start = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .ok_or_else(|| KakeiboError::Validation("年月の指定が正しくありません。".to_string()))?;
    let end = next_start
        .pred_opt()
        .ok_or_else(|| KakeiboError::Validation("年月の指定が正しくありません。".to_string()))?;

    Ok((start, end))
}
