//! 日本の祝日・銀行営業日判定(2000〜2099年)。
//!
//! 外部データを使わず、祝日法の規則(固定の祝日、ハッピーマンデー、
//! 春分・秋分の略算式、振替休日、国民の休日、および 2019〜2021 年の特例)から計算する。
//! 銀行営業日の判定には、土日・日本の祝日に加えて年末年始の銀行休業日(12/31〜1/3)を含める。

use chrono::{Datelike, NaiveDate, Weekday};

/// 祝日判定の対象開始年。
pub const MIN_HOLIDAY_YEAR: i32 = 2000;
/// 祝日判定の対象終了年。
pub const MAX_HOLIDAY_YEAR: i32 = 2099;

/// 指定した日付が日本の祝日(振替休日・国民の休日を含む)であれば `true` を返す。
///
/// 対象範囲(2000〜2099年)外の日付は `false` を返す。
pub fn is_japanese_holiday(date: NaiveDate) -> bool {
    holiday_name(date).is_some()
}

/// 指定した日付が日本の祝日であればその名称を返す。
///
/// 対象範囲(2000〜2099年)外の日付は `None` を返す。
pub fn holiday_name(date: NaiveDate) -> Option<&'static str> {
    let year = date.year();
    if !(MIN_HOLIDAY_YEAR..=MAX_HOLIDAY_YEAR).contains(&year) {
        return None;
    }

    if let Some(name) = statutory_holiday_name(date) {
        return Some(name);
    }
    if is_substitute_holiday(date) {
        return Some("振替休日");
    }
    if is_citizens_holiday(date) {
        return Some("国民の休日");
    }

    None
}

/// 銀行の年末年始休業日(12月31日〜1月3日)であれば `true` を返す。
fn is_bank_year_end_holiday(date: NaiveDate) -> bool {
    matches!((date.month(), date.day()), (12, 31) | (1, 1..=3))
}

/// 指定した日付が銀行の営業日(土日・日本の祝日・12/31〜1/3 でない日)であれば `true` を返す。
pub fn is_bank_business_day(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
        && !is_bank_year_end_holiday(date)
        && !is_japanese_holiday(date)
}

/// 指定した日付が銀行の営業日ならそのまま返し、休業日(土日・祝日・12/31〜1/3)なら次の銀行営業日を返す。
pub fn next_bank_business_day(date: NaiveDate) -> NaiveDate {
    let mut current = date;
    // 連休が何日続いても有限回(日本の祝日・年末年始で最大 10 日程度)で銀行営業日に達する。
    for _ in 0..31 {
        if is_bank_business_day(current) {
            return current;
        }
        match current.succ_opt() {
            Some(next) => current = next,
            None => return current,
        }
    }
    current
}

/// 指定した日付が銀行の営業日ならそのまま返し、休業日(土日・祝日・12/31〜1/3)なら前の銀行営業日を返す。
pub fn previous_bank_business_day(date: NaiveDate) -> NaiveDate {
    let mut current = date;
    // 連休が何日続いても有限回(日本の祝日・年末年始で最大 10 日程度)で銀行営業日に達する。
    for _ in 0..31 {
        if is_bank_business_day(current) {
            return current;
        }
        match current.pred_opt() {
            Some(prev) => current = prev,
            None => return current,
        }
    }
    current
}

/// 祝日法上の「国民の祝日」(振替休日・国民の休日を除く)であれば名称を返す。
fn statutory_holiday_name(date: NaiveDate) -> Option<&'static str> {
    let year = date.year();
    if !(MIN_HOLIDAY_YEAR..=MAX_HOLIDAY_YEAR).contains(&year) {
        return None;
    }
    let month = date.month();
    let day = date.day();

    match (month, day) {
        (1, 1) => Some("元日"),
        (1, _) if is_nth_weekday(date, 2, Weekday::Mon) => Some("成人の日"),
        (2, 11) => Some("建国記念の日"),
        (2, 23) if year >= 2020 => Some("天皇誕生日"),
        (3, d) if d == vernal_equinox_day(year) => Some("春分の日"),
        (4, 29) if year <= 2006 => Some("みどりの日"),
        (4, 29) => Some("昭和の日"),
        (5, 1) if year == 2019 => Some("即位の日"),
        (5, 3) => Some("憲法記念日"),
        (5, 4) if year >= 2007 => Some("みどりの日"),
        (5, 5) => Some("こどもの日"),
        (7, 20) if year <= 2002 => Some("海の日"),
        (7, 23) if year == 2020 => Some("海の日"),
        (7, 24) if year == 2020 => Some("スポーツの日"),
        (7, 22) if year == 2021 => Some("海の日"),
        (7, 23) if year == 2021 => Some("スポーツの日"),
        (7, _)
            if year >= 2003
                && year != 2020
                && year != 2021
                && is_nth_weekday(date, 3, Weekday::Mon) =>
        {
            Some("海の日")
        }
        (8, 10) if year == 2020 => Some("山の日"),
        (8, 8) if year == 2021 => Some("山の日"),
        (8, 11) if year >= 2016 && year != 2020 && year != 2021 => Some("山の日"),
        (9, 15) if year <= 2002 => Some("敬老の日"),
        (9, _) if year >= 2003 && is_nth_weekday(date, 3, Weekday::Mon) => Some("敬老の日"),
        (9, d) if d == autumnal_equinox_day(year) => Some("秋分の日"),
        (10, 22) if year == 2019 => Some("即位礼正殿の儀"),
        (10, _) if year != 2020 && year != 2021 && is_nth_weekday(date, 2, Weekday::Mon) => {
            if year >= 2020 {
                Some("スポーツの日")
            } else {
                Some("体育の日")
            }
        }
        (11, 3) => Some("文化の日"),
        (11, 23) => Some("勤労感謝の日"),
        (12, 23) if year <= 2018 => Some("天皇誕生日"),
        _ => None,
    }
}

/// 指定した日付が、その月の第 `nth` 番目の指定曜日(1始まり)かどうかを返す。
fn is_nth_weekday(date: NaiveDate, nth: u32, weekday: Weekday) -> bool {
    if date.weekday() != weekday {
        return false;
    }
    let start_day = (nth - 1) * 7 + 1;
    let end_day = nth * 7;
    (start_day..=end_day).contains(&date.day())
}

/// 春分の日の「日」(3月)を略算式から求める(2000〜2099年)。
///
/// `floor(20.8431 + 0.242194 * (year - 1980) - floor((year - 1980) / 4))`
/// を整数演算のみで正確に計算する。
fn vernal_equinox_day(year: i32) -> u32 {
    let diff = year - 1980;
    let day = (20_843_100 + 242_194 * diff) / 1_000_000 - (diff / 4);
    day as u32
}

/// 秋分の日の「日」(9月)を略算式から求める(2000〜2099年)。
///
/// `floor(23.2488 + 0.242194 * (year - 1980) - floor((year - 1980) / 4))`
/// を整数演算のみで正確に計算する。
fn autumnal_equinox_day(year: i32) -> u32 {
    let diff = year - 1980;
    let day = (23_248_800 + 242_194 * diff) / 1_000_000 - (diff / 4);
    day as u32
}

/// 振替休日かどうかを判定する。
///
/// - 2000〜2006年: 日曜が国民の祝日なら翌月曜が振替休日
/// - 2007〜2099年: 日曜が国民の祝日なら、その日以降の最も近い「国民の祝日でない日」が振替休日
fn is_substitute_holiday(date: NaiveDate) -> bool {
    if statutory_holiday_name(date).is_some() {
        return false;
    }

    let year = date.year();
    if year <= 2006 {
        if date.weekday() != Weekday::Mon {
            return false;
        }
        return date
            .pred_opt()
            .is_some_and(|prev| statutory_holiday_name(prev).is_some());
    }

    // 2007年以降: 連続する国民の祝日をさかのぼり、その中に日曜の国民の祝日があれば振替休日。
    let mut cursor = date;
    for _ in 0..7 {
        let Some(prev) = cursor.pred_opt() else {
            return false;
        };
        if statutory_holiday_name(prev).is_none() {
            return false;
        }
        if prev.weekday() == Weekday::Sun {
            return true;
        }
        cursor = prev;
    }
    false
}

/// 国民の休日かどうかを判定する(前後を国民の祝日に挟まれた平日)。
fn is_citizens_holiday(date: NaiveDate) -> bool {
    if date.weekday() == Weekday::Sun {
        return false;
    }
    if statutory_holiday_name(date).is_some() {
        return false;
    }
    let Some(prev) = date.pred_opt() else {
        return false;
    };
    let Some(next) = date.succ_opt() else {
        return false;
    };
    statutory_holiday_name(prev).is_some() && statutory_holiday_name(next).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    fn holidays_in_year(year: i32) -> Vec<(NaiveDate, &'static str)> {
        let mut list = Vec::new();
        let mut cursor = ymd(year, 1, 1);
        let end = ymd(year, 12, 31);
        while cursor <= end {
            if let Some(name) = holiday_name(cursor) {
                list.push((cursor, name));
            }
            let Some(next) = cursor.succ_opt() else {
                break;
            };
            cursor = next;
        }
        list
    }

    #[test]
    fn matches_all_japanese_holidays_in_2026() {
        let actual = holidays_in_year(2026);
        let expected = vec![
            (ymd(2026, 1, 1), "元日"),
            (ymd(2026, 1, 12), "成人の日"),
            (ymd(2026, 2, 11), "建国記念の日"),
            (ymd(2026, 2, 23), "天皇誕生日"),
            (ymd(2026, 3, 20), "春分の日"),
            (ymd(2026, 4, 29), "昭和の日"),
            (ymd(2026, 5, 3), "憲法記念日"),
            (ymd(2026, 5, 4), "みどりの日"),
            (ymd(2026, 5, 5), "こどもの日"),
            (ymd(2026, 5, 6), "振替休日"),
            (ymd(2026, 7, 20), "海の日"),
            (ymd(2026, 8, 11), "山の日"),
            (ymd(2026, 9, 21), "敬老の日"),
            (ymd(2026, 9, 22), "国民の休日"),
            (ymd(2026, 9, 23), "秋分の日"),
            (ymd(2026, 10, 12), "スポーツの日"),
            (ymd(2026, 11, 3), "文化の日"),
            (ymd(2026, 11, 23), "勤労感謝の日"),
        ];
        assert_eq!(actual, expected);
    }

    #[test]
    fn matches_all_japanese_holidays_in_2027() {
        let actual = holidays_in_year(2027);
        let expected = vec![
            (ymd(2027, 1, 1), "元日"),
            (ymd(2027, 1, 11), "成人の日"),
            (ymd(2027, 2, 11), "建国記念の日"),
            (ymd(2027, 2, 23), "天皇誕生日"),
            (ymd(2027, 3, 21), "春分の日"),
            (ymd(2027, 3, 22), "振替休日"),
            (ymd(2027, 4, 29), "昭和の日"),
            (ymd(2027, 5, 3), "憲法記念日"),
            (ymd(2027, 5, 4), "みどりの日"),
            (ymd(2027, 5, 5), "こどもの日"),
            (ymd(2027, 7, 19), "海の日"),
            (ymd(2027, 8, 11), "山の日"),
            (ymd(2027, 9, 20), "敬老の日"),
            (ymd(2027, 9, 23), "秋分の日"),
            (ymd(2027, 10, 11), "スポーツの日"),
            (ymd(2027, 11, 3), "文化の日"),
            (ymd(2027, 11, 23), "勤労感謝の日"),
        ];
        assert_eq!(actual, expected);
    }

    #[test]
    fn handles_special_historical_years_2019_2020_2021_and_heisei() {
        // 2018年: 平成の天皇誕生日(12/23が日曜 -> 12/24が振替休日)
        assert_eq!(holiday_name(ymd(2018, 12, 23)), Some("天皇誕生日"));
        assert_eq!(holiday_name(ymd(2018, 12, 24)), Some("振替休日"));
        assert_eq!(holiday_name(ymd(2018, 2, 23)), None);

        // 2019年: 天皇誕生日なし、5/1即位の日で4/30と5/2が国民の休日、10/22即位礼正殿の儀
        assert_eq!(holiday_name(ymd(2019, 2, 23)), None);
        assert_eq!(holiday_name(ymd(2019, 12, 23)), None);
        assert_eq!(holiday_name(ymd(2019, 4, 30)), Some("国民の休日"));
        assert_eq!(holiday_name(ymd(2019, 5, 1)), Some("即位の日"));
        assert_eq!(holiday_name(ymd(2019, 5, 2)), Some("国民の休日"));
        assert_eq!(holiday_name(ymd(2019, 10, 22)), Some("即位礼正殿の儀"));

        // 2020年・2021年: 五輪特例
        assert_eq!(holiday_name(ymd(2020, 7, 23)), Some("海の日"));
        assert_eq!(holiday_name(ymd(2020, 7, 24)), Some("スポーツの日"));
        assert_eq!(holiday_name(ymd(2020, 8, 10)), Some("山の日"));
        assert_eq!(holiday_name(ymd(2020, 10, 12)), None);

        assert_eq!(holiday_name(ymd(2021, 7, 22)), Some("海の日"));
        assert_eq!(holiday_name(ymd(2021, 7, 23)), Some("スポーツの日"));
        assert_eq!(holiday_name(ymd(2021, 8, 8)), Some("山の日"));
        assert_eq!(holiday_name(ymd(2021, 8, 9)), Some("振替休日"));
        assert_eq!(holiday_name(ymd(2021, 10, 11)), None);
    }

    #[test]
    fn handles_boundary_years_and_out_of_range() {
        // 2000年・2099年は対象内
        assert!(is_japanese_holiday(ymd(2000, 1, 1)));
        assert!(is_japanese_holiday(ymd(2099, 11, 23)));
        // 対象外は false
        assert!(!is_japanese_holiday(ymd(1999, 1, 1)));
        assert!(!is_japanese_holiday(ymd(2100, 1, 1)));
    }

    #[test]
    fn next_bank_business_day_shifts_weekends_and_consecutive_holidays() {
        // 平日そのまま
        assert_eq!(next_bank_business_day(ymd(2026, 12, 22)), ymd(2026, 12, 22));
        // 2026-12-27(日) -> 12/28(月)
        assert_eq!(next_bank_business_day(ymd(2026, 12, 27)), ymd(2026, 12, 28));
        // 2026-12-26(土) -> 12/28(月)
        assert_eq!(next_bank_business_day(ymd(2026, 12, 26)), ymd(2026, 12, 28));
        // 2027-01-10(日) -> 1/11(月・成人の日) -> 1/12(火)
        assert_eq!(next_bank_business_day(ymd(2027, 1, 10)), ymd(2027, 1, 12));
        // 2026年のGW: 5/2(土) -> 5/3(日・祝) -> 5/4(祝) -> 5/5(祝) -> 5/6(振替) -> 5/7(木)
        assert_eq!(next_bank_business_day(ymd(2026, 5, 2)), ymd(2026, 5, 7));
        // 2026年のシルバーウィーク: 9/19(土) -> 9/20(日) -> 9/21(祝) -> 9/22(国民の休日) -> 9/23(祝) -> 9/24(木)
        assert_eq!(next_bank_business_day(ymd(2026, 9, 19)), ymd(2026, 9, 24));
    }

    #[test]
    fn bank_business_day_treats_year_end_and_new_year_as_holidays() {
        // 2026-12-30(水)は銀行営業日
        assert!(is_bank_business_day(ymd(2026, 12, 30)));
        assert_eq!(next_bank_business_day(ymd(2026, 12, 30)), ymd(2026, 12, 30));

        // 2026-12-31(木)は祝日ではないが銀行休業日 -> 2027-01-04(月)
        assert!(!is_japanese_holiday(ymd(2026, 12, 31)));
        assert_eq!(holiday_name(ymd(2026, 12, 31)), None);
        assert!(!is_bank_business_day(ymd(2026, 12, 31)));
        assert_eq!(next_bank_business_day(ymd(2026, 12, 31)), ymd(2027, 1, 4));
        assert!(is_bank_business_day(ymd(2027, 1, 4)));

        // 2025-01-02(木)・2025-01-03(金)は土日でも祝日でもないが銀行休業日
        assert_eq!(ymd(2025, 1, 2).weekday(), Weekday::Thu);
        assert_eq!(ymd(2025, 1, 3).weekday(), Weekday::Fri);
        assert!(!is_japanese_holiday(ymd(2025, 1, 2)));
        assert!(!is_japanese_holiday(ymd(2025, 1, 3)));
        assert!(!is_bank_business_day(ymd(2025, 1, 2)));
        assert!(!is_bank_business_day(ymd(2025, 1, 3)));
        // 2025-01-04(土)・2025-01-05(日)を経て 2025-01-06(月)へずれる
        assert_eq!(next_bank_business_day(ymd(2024, 12, 31)), ymd(2025, 1, 6));
        assert_eq!(next_bank_business_day(ymd(2025, 1, 2)), ymd(2025, 1, 6));
        assert_eq!(next_bank_business_day(ymd(2025, 1, 3)), ymd(2025, 1, 6));

        // 2025-12-31(水) -> 2026-01-04(日)のため 2026-01-05(月)へずれる
        assert_eq!(ymd(2025, 12, 31).weekday(), Weekday::Wed);
        assert_eq!(ymd(2026, 1, 2).weekday(), Weekday::Fri);
        assert!(!is_bank_business_day(ymd(2026, 1, 2)));
        assert_eq!(next_bank_business_day(ymd(2025, 12, 31)), ymd(2026, 1, 5));
        assert_eq!(next_bank_business_day(ymd(2026, 1, 2)), ymd(2026, 1, 5));
    }

    #[test]
    fn previous_bank_business_day_shifts_weekends_holidays_and_year_end() {
        // 平日そのまま
        assert_eq!(
            previous_bank_business_day(ymd(2026, 12, 25)),
            ymd(2026, 12, 25)
        );
        // 2026-12-26(土)・12-27(日) -> 12/25(金)
        assert_eq!(
            previous_bank_business_day(ymd(2026, 12, 26)),
            ymd(2026, 12, 25)
        );
        assert_eq!(
            previous_bank_business_day(ymd(2026, 12, 27)),
            ymd(2026, 12, 25)
        );
        // 2027-01-11(月・成人の日) -> 1/8(金)
        assert_eq!(
            previous_bank_business_day(ymd(2027, 1, 11)),
            ymd(2027, 1, 8)
        );
        // 2026年のGW: 5/6(振替) -> 5/5 -> 5/4 -> 5/3 -> 5/2(土) -> 5/1(金)
        assert_eq!(previous_bank_business_day(ymd(2026, 5, 6)), ymd(2026, 5, 1));
        // 2026年のシルバーウィーク: 9/23(秋分の日) -> 9/22(国民の休日) -> 9/21(敬老の日) -> 9/20(日) -> 9/19(土) -> 9/18(金)
        assert_eq!(
            previous_bank_business_day(ymd(2026, 9, 23)),
            ymd(2026, 9, 18)
        );
        // 年末年始: 2026-12-31(木) -> 12/30(水)、2027-01-03(日) -> 2026-12-30(水)
        assert_eq!(
            previous_bank_business_day(ymd(2026, 12, 31)),
            ymd(2026, 12, 30)
        );
        assert_eq!(
            previous_bank_business_day(ymd(2027, 1, 3)),
            ymd(2026, 12, 30)
        );
    }
}
