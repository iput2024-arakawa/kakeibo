//! 締め日・支払日およびローン返済予定の純粋計算(DB非依存)。

use chrono::{Datelike, NaiveDate};

use crate::error::{KakeiboError, Result};
use crate::holiday::next_bank_business_day;

/// 締め日・支払日で「月末」を表す値。
pub const END_OF_MONTH_DAY: u32 = 31;
/// ローン・分割の最大回数(50年分)。
pub const MAX_PAYMENT_COUNT: u32 = 600;

/// 年月を表す値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonth {
    pub year: i32,
    pub month: u32,
}

impl YearMonth {
    /// 年月を生成する。
    pub fn new(year: i32, month: u32) -> Result<Self> {
        if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err(KakeiboError::Validation(
                "年月の指定が正しくありません。".to_string(),
            ));
        }
        Ok(Self { year, month })
    }

    /// `NaiveDate` から年月を取り出す。
    pub fn from_date(date: NaiveDate) -> Self {
        Self {
            year: date.year(),
            month: date.month(),
        }
    }

    /// 指定した月数だけ前後に移動した年月を返す。
    pub fn add_months(self, delta: i32) -> Result<Self> {
        let total = self
            .year
            .checked_mul(12)
            .and_then(|v| v.checked_add(i32::try_from(self.month - 1).ok()?))
            .and_then(|v| v.checked_add(delta))
            .ok_or_else(|| {
                KakeiboError::Validation("年月の計算範囲を超えています。".to_string())
            })?;

        let new_year = total.div_euclid(12);
        let new_month = u32::try_from(total.rem_euclid(12) + 1)
            .map_err(|_| KakeiboError::Validation("年月の計算範囲を超えています。".to_string()))?;

        Self::new(new_year, new_month)
    }

    /// この月の日数(28〜31)を返す。
    pub fn days_in_month(self) -> Result<u32> {
        let next = self.add_months(1)?;
        let next_first = NaiveDate::from_ymd_opt(next.year, next.month, 1)
            .ok_or_else(|| KakeiboError::Validation("日付の計算に失敗しました。".to_string()))?;
        let last = next_first
            .pred_opt()
            .ok_or_else(|| KakeiboError::Validation("日付の計算に失敗しました。".to_string()))?;
        Ok(last.day())
    }

    /// 指定した日(1〜31)をその月の範囲に丸めた日付を返す。
    ///
    /// 31 や、2月の30日などその月に存在しない日は月末になる。
    pub fn day_clamped(self, day: u32) -> Result<NaiveDate> {
        if !(1..=31).contains(&day) {
            return Err(KakeiboError::Validation(
                "日付は 1〜31 の範囲で指定してください。".to_string(),
            ));
        }
        let max_day = self.days_in_month()?;
        let actual_day = day.min(max_day);
        NaiveDate::from_ymd_opt(self.year, self.month, actual_day)
            .ok_or_else(|| KakeiboError::Validation("日付の計算に失敗しました。".to_string()))
    }
}

/// カードの締め日・支払日のルール。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BillingRule {
    /// 締め日(1〜31。31 は月末締め)。
    pub closing_day: u32,
    /// 支払日(1〜31。31 は月末払い)。
    pub payment_day: u32,
    /// 締めの何か月後に払うか(1 または 2)。
    pub payment_month_offset: u32,
}

impl BillingRule {
    /// ルールの妥当性を検査する。
    pub fn validate(self) -> Result<()> {
        if !(1..=31).contains(&self.closing_day) {
            return Err(KakeiboError::Validation(
                "締め日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
            ));
        }
        if !(1..=31).contains(&self.payment_day) {
            return Err(KakeiboError::Validation(
                "支払日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
            ));
        }
        if !matches!(self.payment_month_offset, 1 | 2) {
            return Err(KakeiboError::Validation(
                "支払月は翌月(1)または翌々月(2)を指定してください。".to_string(),
            ));
        }
        Ok(())
    }
}

/// 1回分のカード請求期間と支払日。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BillingCycle {
    /// どの締め月に属するか。
    pub closing_month: YearMonth,
    /// どの支払月に属するか。
    pub payment_month: YearMonth,
    /// 利用期間の開始日(含む)。
    pub period_start: NaiveDate,
    /// 利用期間の終了日(締め日・含む)。
    pub period_end: NaiveDate,
    /// 規定の支払日(銀行休業日による調整前)。
    pub scheduled_payment_on: NaiveDate,
    /// 実際の支払日(銀行休業日なら翌銀行営業日にずらした日)。
    pub actual_payment_on: NaiveDate,
}

impl BillingCycle {
    /// 銀行休業日(土日・祝日・年末年始)のため支払日が後ろにずれているかどうかを返す。
    pub fn is_shifted(&self) -> bool {
        self.actual_payment_on != self.scheduled_payment_on
    }
}

/// 指定した締め月の請求期間と支払日を求める。
pub fn billing_cycle_for_closing_month(
    closing_month: YearMonth,
    rule: BillingRule,
) -> Result<BillingCycle> {
    rule.validate()?;

    let prev_closing_month = closing_month.add_months(-1)?;
    let prev_closing_end = prev_closing_month.day_clamped(rule.closing_day)?;
    let period_start = prev_closing_end.succ_opt().ok_or_else(|| {
        KakeiboError::Validation("請求期間の計算範囲を超えています。".to_string())
    })?;
    let period_end = closing_month.day_clamped(rule.closing_day)?;

    let offset = i32::try_from(rule.payment_month_offset)
        .map_err(|_| KakeiboError::Validation("支払月の指定が不正です。".to_string()))?;
    let payment_month = closing_month.add_months(offset)?;
    let scheduled_payment_on = payment_month.day_clamped(rule.payment_day)?;
    let actual_payment_on = next_bank_business_day(scheduled_payment_on);

    Ok(BillingCycle {
        closing_month,
        payment_month,
        period_start,
        period_end,
        scheduled_payment_on,
        actual_payment_on,
    })
}

/// 指定した支払月の請求期間と支払日を求める。
pub fn billing_cycle_for_payment_month(
    payment_month: YearMonth,
    rule: BillingRule,
) -> Result<BillingCycle> {
    rule.validate()?;

    let offset = i32::try_from(rule.payment_month_offset)
        .map_err(|_| KakeiboError::Validation("支払月の指定が不正です。".to_string()))?;
    let closing_month = payment_month.add_months(-offset)?;
    billing_cycle_for_closing_month(closing_month, rule)
}

/// 利用日とカードのルールから、属する締めと支払日を求める。
pub fn billing_cycle_for_usage(used_on: NaiveDate, rule: BillingRule) -> Result<BillingCycle> {
    rule.validate()?;

    let ym = YearMonth::from_date(used_on);
    let closing_this_month = ym.day_clamped(rule.closing_day)?;
    let closing_month = if used_on <= closing_this_month {
        ym
    } else {
        ym.add_months(1)?
    };
    billing_cycle_for_closing_month(closing_month, rule)
}

/// 基準日以降で最も近い支払日を持つ請求サイクルを求める。
///
/// 基準日当日が実際の支払日である場合、そのサイクルを返す。
/// 月末払いが銀行休業日で翌月頭にずれるケースも考慮するため、前月の支払月から確認する。
pub fn next_billing_cycle(as_of: NaiveDate, rule: BillingRule) -> Result<BillingCycle> {
    rule.validate()?;

    let start_ym = YearMonth::from_date(as_of).add_months(-1)?;
    for step in 0..=3 {
        let pm = start_ym.add_months(step)?;
        let cycle = billing_cycle_for_payment_month(pm, rule)?;
        if cycle.actual_payment_on >= as_of {
            return Ok(cycle);
        }
    }

    Err(KakeiboError::Validation(
        "次回支払日の計算に失敗しました。".to_string(),
    ))
}

/// 実際の支払日が `[start, end]`(両端含む)に入る請求サイクルをすべて支払日順で返す。
pub fn billing_cycles_in_payment_range(
    start: NaiveDate,
    end: NaiveDate,
    rule: BillingRule,
) -> Result<Vec<BillingCycle>> {
    rule.validate()?;
    if end < start {
        return Ok(Vec::new());
    }

    let first_pm = YearMonth::from_date(start).add_months(-1)?;
    let last_pm = YearMonth::from_date(end).add_months(1)?;

    let mut cycles = Vec::new();
    let mut current = first_pm;
    while current <= last_pm {
        let cycle = billing_cycle_for_payment_month(current, rule)?;
        if cycle.actual_payment_on >= start && cycle.actual_payment_on <= end {
            cycles.push(cycle);
        }
        current = current.add_months(1)?;
    }

    Ok(cycles)
}

/// ローン・分割払いの計算用ルール。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanScheduleRule {
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub first_payment_on: NaiveDate,
    pub payment_count: u32,
    pub payment_day: u32,
}

/// ローン・分割払いの1回分の返済予定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanInstallment {
    /// 何回目の返済か(1始まり)。
    pub installment_number: u32,
    /// 規定の支払日(銀行休業日の調整前)。
    pub scheduled_payment_on: NaiveDate,
    /// 実際の支払日(銀行休業日なら翌銀行営業日にずらした日)。
    pub actual_payment_on: NaiveDate,
    /// この回の支払額(円)。
    pub amount: i64,
}

impl LoanInstallment {
    /// 銀行休業日(土日・祝日・年末年始)のため支払日が後ろにずれているかどうかを返す。
    pub fn is_shifted(&self) -> bool {
        self.actual_payment_on != self.scheduled_payment_on
    }
}

/// 基準日から見たローン・分割払いの返済進捗。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanProgress {
    pub paid_count: u32,
    pub remaining_count: u32,
    pub paid_amount: i64,
    pub remaining_amount: i64,
    /// 最終回の実際の支払日(完済予定日)。
    pub final_payment_on: NaiveDate,
    /// 最終回の支払額。
    pub final_amount: i64,
    /// 基準日より後の最も近い返済予定(完済済みなら `None`)。
    pub next_payment: Option<LoanInstallment>,
}

/// 最終回の支払額 `total_amount - monthly_amount * (payment_count - 1)` を計算し検証する。
///
/// - 最終回が 0 円以下の場合はエラー
/// - 最終回が `monthly_amount * 2` 以上(毎月の額を大きく超える)の場合はエラー
pub fn calculate_final_installment_amount(
    total_amount: i64,
    monthly_amount: i64,
    payment_count: u32,
) -> Result<i64> {
    if total_amount <= 0 {
        return Err(KakeiboError::Validation(
            "支払総額は 1 円以上で入力してください。".to_string(),
        ));
    }
    if monthly_amount <= 0 {
        return Err(KakeiboError::Validation(
            "毎月の支払額は 1 円以上で入力してください。".to_string(),
        ));
    }
    if payment_count == 0 || payment_count > MAX_PAYMENT_COUNT {
        return Err(KakeiboError::Validation(format!(
            "支払回数は 1〜{MAX_PAYMENT_COUNT} 回の範囲で入力してください。"
        )));
    }

    let prior_count = i64::from(payment_count - 1);
    let prior_total = monthly_amount.checked_mul(prior_count).ok_or_else(|| {
        KakeiboError::Validation("支払総額または毎月の支払額が大きすぎます。".to_string())
    })?;
    let final_amount = total_amount.checked_sub(prior_total).ok_or_else(|| {
        KakeiboError::Validation("最終回の支払額を計算できませんでした。".to_string())
    })?;

    if final_amount <= 0 {
        return Err(KakeiboError::Validation(
            "最終回の支払額が 0 円以下になります。支払総額・毎月の支払額・回数を見直してください。"
                .to_string(),
        ));
    }

    let max_final = monthly_amount
        .checked_mul(2)
        .ok_or_else(|| KakeiboError::Validation("毎月の支払額が大きすぎます。".to_string()))?;
    if final_amount >= max_final {
        return Err(KakeiboError::Validation(
            "最終回の支払額が毎月の支払額を大きく超えています。支払総額・毎月の支払額・回数を見直してください。"
                .to_string(),
        ));
    }

    Ok(final_amount)
}

/// ローン・分割払いの全返済予定(1回目〜最終回)を生成する。
pub fn generate_loan_schedule(rule: LoanScheduleRule) -> Result<Vec<LoanInstallment>> {
    if !(1..=31).contains(&rule.payment_day) {
        return Err(KakeiboError::Validation(
            "毎月の支払日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
        ));
    }
    let final_amount = calculate_final_installment_amount(
        rule.total_amount,
        rule.monthly_amount,
        rule.payment_count,
    )?;

    let first_ym = YearMonth::from_date(rule.first_payment_on);
    let mut schedule = Vec::with_capacity(rule.payment_count as usize);

    for idx in 0..rule.payment_count {
        let scheduled_payment_on = if idx == 0 {
            rule.first_payment_on
        } else {
            let offset = i32::try_from(idx).map_err(|_| {
                KakeiboError::Validation("支払回数の計算範囲を超えています。".to_string())
            })?;
            first_ym.add_months(offset)?.day_clamped(rule.payment_day)?
        };
        let actual_payment_on = next_bank_business_day(scheduled_payment_on);
        let amount = if idx + 1 == rule.payment_count {
            final_amount
        } else {
            rule.monthly_amount
        };

        schedule.push(LoanInstallment {
            installment_number: idx + 1,
            scheduled_payment_on,
            actual_payment_on,
            amount,
        });
    }

    Ok(schedule)
}

/// 基準日におけるローン・分割払いの返済進捗を計算する。
///
/// 実際の支払日が基準日以前(`actual_payment_on <= as_of`)の回を支払済みとみなす。
pub fn calculate_loan_progress(rule: LoanScheduleRule, as_of: NaiveDate) -> Result<LoanProgress> {
    let schedule = generate_loan_schedule(rule)?;
    let last = schedule
        .last()
        .copied()
        .ok_or_else(|| KakeiboError::Validation("返済予定を生成できませんでした。".to_string()))?;

    let mut paid_count: u32 = 0;
    let mut paid_amount: i64 = 0;
    let mut next_payment: Option<LoanInstallment> = None;

    for item in &schedule {
        if item.actual_payment_on <= as_of {
            paid_count += 1;
            paid_amount += item.amount;
        } else if next_payment.is_none() {
            next_payment = Some(*item);
        }
    }

    let remaining_count = rule.payment_count - paid_count;
    let remaining_amount = rule.total_amount - paid_amount;

    Ok(LoanProgress {
        paid_count,
        remaining_count,
        paid_amount,
        remaining_amount,
        final_payment_on: last.actual_payment_on,
        final_amount: last.amount,
        next_payment,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[test]
    fn rakuten_end_of_month_closing_next_month_27_shifts_sunday() {
        let rule = BillingRule {
            closing_day: 31,
            payment_day: 27,
            payment_month_offset: 1,
        };

        // 2026年11月利用分 -> 2026年12月27日(日)が規定日 -> 12月28日(月)にずれる
        let cycle = billing_cycle_for_usage(ymd(2026, 11, 15), rule).expect("計算成功");
        assert_eq!(
            cycle.closing_month,
            YearMonth {
                year: 2026,
                month: 11
            }
        );
        assert_eq!(
            cycle.payment_month,
            YearMonth {
                year: 2026,
                month: 12
            }
        );
        assert_eq!(cycle.period_start, ymd(2026, 11, 1));
        assert_eq!(cycle.period_end, ymd(2026, 11, 30));
        assert_eq!(cycle.scheduled_payment_on, ymd(2026, 12, 27));
        assert_eq!(cycle.actual_payment_on, ymd(2026, 12, 28));
        assert!(cycle.is_shifted());
    }

    #[test]
    fn jcb_15th_closing_next_month_10th_across_year_and_holiday() {
        let rule = BillingRule {
            closing_day: 15,
            payment_day: 10,
            payment_month_offset: 1,
        };

        // 12月15日利用 -> 12月締め -> 翌年1月10日(日) -> 1月11日(成人の日) -> 1月12日(火)
        let on_closing = billing_cycle_for_usage(ymd(2026, 12, 15), rule).expect("計算成功");
        assert_eq!(
            on_closing.closing_month,
            YearMonth {
                year: 2026,
                month: 12
            }
        );
        assert_eq!(
            on_closing.payment_month,
            YearMonth {
                year: 2027,
                month: 1
            }
        );
        assert_eq!(on_closing.period_start, ymd(2026, 11, 16));
        assert_eq!(on_closing.period_end, ymd(2026, 12, 15));
        assert_eq!(on_closing.scheduled_payment_on, ymd(2027, 1, 10));
        assert_eq!(on_closing.actual_payment_on, ymd(2027, 1, 12));
        assert!(on_closing.is_shifted());

        // 12月16日利用 -> 翌年1月締め -> 2027年2月10日(水)
        let after_closing = billing_cycle_for_usage(ymd(2026, 12, 16), rule).expect("計算成功");
        assert_eq!(
            after_closing.closing_month,
            YearMonth {
                year: 2027,
                month: 1
            }
        );
        assert_eq!(
            after_closing.payment_month,
            YearMonth {
                year: 2027,
                month: 2
            }
        );
        assert_eq!(after_closing.period_start, ymd(2026, 12, 16));
        assert_eq!(after_closing.period_end, ymd(2027, 1, 15));
        assert_eq!(after_closing.scheduled_payment_on, ymd(2027, 2, 10));
        assert_eq!(after_closing.actual_payment_on, ymd(2027, 2, 10));
        assert!(!after_closing.is_shifted());
    }

    #[test]
    fn handles_february_leap_year_and_missing_31st_with_two_month_offset() {
        let rule = BillingRule {
            closing_day: 30,
            payment_day: 31,
            payment_month_offset: 2,
        };

        // 平年 2027年2月締め(1/31〜2/28) -> 4月末払い(4/30)
        let normal_feb = billing_cycle_for_payment_month(
            YearMonth {
                year: 2027,
                month: 4,
            },
            rule,
        )
        .expect("計算成功");
        assert_eq!(normal_feb.period_start, ymd(2027, 1, 31));
        assert_eq!(normal_feb.period_end, ymd(2027, 2, 28));
        assert_eq!(normal_feb.scheduled_payment_on, ymd(2027, 4, 30));
        assert_eq!(normal_feb.actual_payment_on, ymd(2027, 4, 30));

        // 1/31 の利用は 2027年2月締めに入る
        let jan31 = billing_cycle_for_usage(ymd(2027, 1, 31), rule).expect("計算成功");
        assert_eq!(
            jan31.closing_month,
            YearMonth {
                year: 2027,
                month: 2
            }
        );
        assert_eq!(jan31.period_start, ymd(2027, 1, 31));
        assert_eq!(jan31.period_end, ymd(2027, 2, 28));

        // うるう年 2024年2月締め(1/31〜2/29) -> 4月末払い(4/30)
        let leap_feb = billing_cycle_for_payment_month(
            YearMonth {
                year: 2024,
                month: 4,
            },
            rule,
        )
        .expect("計算成功");
        assert_eq!(leap_feb.period_start, ymd(2024, 1, 31));
        assert_eq!(leap_feb.period_end, ymd(2024, 2, 29));
        assert_eq!(leap_feb.scheduled_payment_on, ymd(2024, 4, 30));

        // 2024年2月29日の利用は 2024年2月締めに入る
        let feb29 = billing_cycle_for_usage(ymd(2024, 2, 29), rule).expect("計算成功");
        assert_eq!(
            feb29.closing_month,
            YearMonth {
                year: 2024,
                month: 2
            }
        );
    }

    #[test]
    fn adjacent_cycles_cover_every_day_without_gap_or_overlap() {
        for closing_day in [1, 10, 15, 28, 29, 30, 31] {
            let rule = BillingRule {
                closing_day,
                payment_day: 27,
                payment_month_offset: 1,
            };
            // うるう年(2024)と平年(2025)の2年分すべての日にちを検証
            let mut date = ymd(2024, 1, 1);
            let end = ymd(2025, 12, 31);
            while date <= end {
                let cycle = billing_cycle_for_usage(date, rule).expect("計算成功");
                assert!(
                    date >= cycle.period_start && date <= cycle.period_end,
                    "closing_day={closing_day}, date={date}, period={}..={}",
                    cycle.period_start,
                    cycle.period_end
                );
                date = date.succ_opt().expect("翌日");
            }
        }
    }

    #[test]
    fn next_billing_cycle_handles_month_end_shifted_into_next_month() {
        let rule = BillingRule {
            closing_day: 31,
            payment_day: 31,
            payment_month_offset: 1,
        };
        // 2026年5月31日は日曜 -> 実際の支払日は 2026年6月1日(月)
        let on_shifted_day = next_billing_cycle(ymd(2026, 6, 1), rule).expect("計算成功");
        assert_eq!(
            on_shifted_day.payment_month,
            YearMonth {
                year: 2026,
                month: 5
            }
        );
        assert_eq!(on_shifted_day.scheduled_payment_on, ymd(2026, 5, 31));
        assert_eq!(on_shifted_day.actual_payment_on, ymd(2026, 6, 1));

        // 翌日(6月2日)には 2026年6月払い(6/30) が次回になる
        let after_shifted_day = next_billing_cycle(ymd(2026, 6, 2), rule).expect("計算成功");
        assert_eq!(
            after_shifted_day.payment_month,
            YearMonth {
                year: 2026,
                month: 6
            }
        );
        assert_eq!(after_shifted_day.actual_payment_on, ymd(2026, 6, 30));
    }

    #[test]
    fn month_end_card_december_payment_shifts_past_bank_year_end_holidays() {
        let rule = BillingRule {
            closing_day: 31,
            payment_day: 31,
            payment_month_offset: 1,
        };

        // 2026年11月利用 -> 2026年12月払い(12/31木) -> 銀行休業日(12/31〜1/3)のため 2027-01-04(月)
        let dec_2026 = billing_cycle_for_usage(ymd(2026, 11, 20), rule).expect("計算成功");
        assert_eq!(
            dec_2026.payment_month,
            YearMonth {
                year: 2026,
                month: 12
            }
        );
        assert_eq!(dec_2026.scheduled_payment_on, ymd(2026, 12, 31));
        assert_eq!(dec_2026.actual_payment_on, ymd(2027, 1, 4));
        assert!(dec_2026.is_shifted());

        // 2027-01-04 時点の次回請求は 2026年12月払い分になる
        let next_on_jan4 = next_billing_cycle(ymd(2027, 1, 4), rule).expect("計算成功");
        assert_eq!(
            next_on_jan4.payment_month,
            YearMonth {
                year: 2026,
                month: 12
            }
        );
        assert_eq!(next_on_jan4.actual_payment_on, ymd(2027, 1, 4));

        // 2025年11月利用 -> 2025年12月払い(12/31水) -> 2026-01-04(日)を経て 2026-01-05(月)
        let dec_2025 = billing_cycle_for_payment_month(
            YearMonth {
                year: 2025,
                month: 12,
            },
            rule,
        )
        .expect("計算成功");
        assert_eq!(dec_2025.scheduled_payment_on, ymd(2025, 12, 31));
        assert_eq!(dec_2025.actual_payment_on, ymd(2026, 1, 5));
        assert!(dec_2025.is_shifted());
    }

    #[test]
    fn validates_billing_rule() {
        for bad in [
            BillingRule {
                closing_day: 0,
                payment_day: 27,
                payment_month_offset: 1,
            },
            BillingRule {
                closing_day: 32,
                payment_day: 27,
                payment_month_offset: 1,
            },
            BillingRule {
                closing_day: 31,
                payment_day: 0,
                payment_month_offset: 1,
            },
            BillingRule {
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 0,
            },
            BillingRule {
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 3,
            },
        ] {
            assert!(matches!(bad.validate(), Err(KakeiboError::Validation(_))));
        }
    }

    #[test]
    fn loan_schedule_adjusts_final_amount_and_shifts_holidays() {
        let rule = LoanScheduleRule {
            total_amount: 100_000,
            monthly_amount: 33_300,
            first_payment_on: ymd(2026, 12, 27), // 日曜 -> 12/28(月)
            payment_count: 3,
            payment_day: 27,
        };

        let schedule = generate_loan_schedule(rule).expect("スケジュール生成");
        assert_eq!(schedule.len(), 3);

        assert_eq!(schedule[0].installment_number, 1);
        assert_eq!(schedule[0].scheduled_payment_on, ymd(2026, 12, 27));
        assert_eq!(schedule[0].actual_payment_on, ymd(2026, 12, 28));
        assert_eq!(schedule[0].amount, 33_300);

        assert_eq!(schedule[1].installment_number, 2);
        assert_eq!(schedule[1].scheduled_payment_on, ymd(2027, 1, 27));
        assert_eq!(schedule[1].actual_payment_on, ymd(2027, 1, 27));
        assert_eq!(schedule[1].amount, 33_300);

        assert_eq!(schedule[2].installment_number, 3);
        assert_eq!(schedule[2].scheduled_payment_on, ymd(2027, 2, 27)); // 土曜 -> 3/1(月)
        assert_eq!(schedule[2].actual_payment_on, ymd(2027, 3, 1));
        assert_eq!(schedule[2].amount, 33_400);

        let sum: i64 = schedule.iter().map(|i| i.amount).sum();
        assert_eq!(sum, 100_000);
    }

    #[test]
    fn loan_schedule_handles_end_of_month_across_february_and_leap_year() {
        let rule = LoanScheduleRule {
            total_amount: 40_000,
            monthly_amount: 10_000,
            first_payment_on: ymd(2024, 1, 31),
            payment_count: 4,
            payment_day: 31,
        };
        let schedule = generate_loan_schedule(rule).expect("スケジュール生成");
        assert_eq!(schedule[0].scheduled_payment_on, ymd(2024, 1, 31));
        assert_eq!(schedule[1].scheduled_payment_on, ymd(2024, 2, 29)); // うるう年
        assert_eq!(schedule[2].scheduled_payment_on, ymd(2024, 3, 31)); // 日曜 -> 4/1
        assert_eq!(schedule[2].actual_payment_on, ymd(2024, 4, 1));
        assert_eq!(schedule[3].scheduled_payment_on, ymd(2024, 4, 30));
    }

    #[test]
    fn loan_schedule_shifts_december_31_across_year_end_bank_holidays() {
        let rule = LoanScheduleRule {
            total_amount: 20_000,
            monthly_amount: 10_000,
            first_payment_on: ymd(2026, 11, 30),
            payment_count: 2,
            payment_day: 31,
        };
        let schedule = generate_loan_schedule(rule).expect("スケジュール生成");
        assert_eq!(schedule[0].scheduled_payment_on, ymd(2026, 11, 30));
        assert_eq!(schedule[0].actual_payment_on, ymd(2026, 11, 30));
        assert_eq!(schedule[1].scheduled_payment_on, ymd(2026, 12, 31));
        assert_eq!(schedule[1].actual_payment_on, ymd(2027, 1, 4));
        assert!(schedule[1].is_shifted());
    }

    #[test]
    fn loan_progress_treats_payments_on_or_before_as_of_as_paid() {
        let rule = LoanScheduleRule {
            total_amount: 100_000,
            monthly_amount: 33_300,
            first_payment_on: ymd(2026, 12, 27), // actual: 12/28
            payment_count: 3,
            payment_day: 27,
        };

        // 初回支払日(12/28)の前日 -> まだ 0 回支払済み
        let before_first = calculate_loan_progress(rule, ymd(2026, 12, 27)).expect("進捗計算");
        assert_eq!(before_first.paid_count, 0);
        assert_eq!(before_first.remaining_count, 3);
        assert_eq!(before_first.paid_amount, 0);
        assert_eq!(before_first.remaining_amount, 100_000);
        assert_eq!(before_first.final_payment_on, ymd(2027, 3, 1));
        assert_eq!(
            before_first
                .next_payment
                .expect("次回あり")
                .actual_payment_on,
            ymd(2026, 12, 28)
        );

        // 初回支払日当日(12/28) -> 1回支払済み
        let on_first = calculate_loan_progress(rule, ymd(2026, 12, 28)).expect("進捗計算");
        assert_eq!(on_first.paid_count, 1);
        assert_eq!(on_first.remaining_count, 2);
        assert_eq!(on_first.paid_amount, 33_300);
        assert_eq!(on_first.remaining_amount, 66_700);
        assert_eq!(
            on_first.next_payment.expect("次回あり").actual_payment_on,
            ymd(2027, 1, 27)
        );

        // 最終回当日(3/1) -> 完済
        let completed = calculate_loan_progress(rule, ymd(2027, 3, 1)).expect("進捗計算");
        assert_eq!(completed.paid_count, 3);
        assert_eq!(completed.remaining_count, 0);
        assert_eq!(completed.paid_amount, 100_000);
        assert_eq!(completed.remaining_amount, 0);
        assert_eq!(completed.next_payment, None);
    }

    #[test]
    fn rejects_invalid_final_installment_amounts() {
        // 最終回が 0 円
        let zero = calculate_final_installment_amount(20_000, 10_000, 3);
        assert!(matches!(zero, Err(KakeiboError::Validation(_))));

        // 最終回が負数
        let negative = calculate_final_installment_amount(15_000, 10_000, 3);
        assert!(matches!(negative, Err(KakeiboError::Validation(_))));

        // 最終回が毎月の額の 2 倍以上
        let too_large = calculate_final_installment_amount(40_000, 10_000, 3);
        assert!(matches!(too_large, Err(KakeiboError::Validation(_))));

        // 最終回が 2 倍未満(例: 19,999 円)は OK
        let within_limit = calculate_final_installment_amount(39_999, 10_000, 3).expect("許可");
        assert_eq!(within_limit, 19_999);

        // 1回払い: total == monthly は OK、2倍以上はエラー
        assert_eq!(
            calculate_final_installment_amount(50_000, 50_000, 1).expect("1回払いOK"),
            50_000
        );
        assert!(matches!(
            calculate_final_installment_amount(50_000, 25_000, 1),
            Err(KakeiboError::Validation(_))
        ));
    }
}
