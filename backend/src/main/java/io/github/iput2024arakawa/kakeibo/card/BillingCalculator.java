package io.github.iput2024arakawa.kakeibo.card;

import java.time.DayOfWeek;
import java.time.LocalDate;
import java.time.YearMonth;

/** 締め日・支払日のルールから請求期間と支払日を計算する(DBなし) */
public final class BillingCalculator {

	/** 締め日が「月末」を表す値 */
	public static final int END_OF_MONTH = 99;

	public record BillingPeriod(LocalDate periodStart, LocalDate periodEnd, LocalDate paymentDate) {

		/** 土日は翌営業日にずれることがあるので画面で注記する(祝日は判定しない) */
		public boolean paymentOnWeekend() {
			DayOfWeek day = paymentDate.getDayOfWeek();
			return day == DayOfWeek.SATURDAY || day == DayOfWeek.SUNDAY;
		}
	}

	private BillingCalculator() {
	}

	/**
	 * @param paymentMonth 支払いがある月
	 */
	public static BillingPeriod forPaymentMonth(YearMonth paymentMonth, int closingDay, int paymentDay,
			int paymentMonthOffset) {
		YearMonth closingMonth = paymentMonth.minusMonths(paymentMonthOffset);
		LocalDate end = dayIn(closingMonth, closingDay);
		LocalDate start = dayIn(closingMonth.minusMonths(1), closingDay).plusDays(1);
		return new BillingPeriod(start, end, dayIn(paymentMonth, paymentDay));
	}

	/** today 以降で一番近い支払いの月 */
	public static YearMonth nextPaymentMonth(LocalDate today, int paymentDay) {
		YearMonth month = YearMonth.from(today);
		return dayIn(month, paymentDay).isBefore(today) ? month.plusMonths(1) : month;
	}

	/** その月に無い日(2月30日など)は月末にする */
	private static LocalDate dayIn(YearMonth month, int day) {
		return month.atDay(Math.min(day, month.lengthOfMonth()));
	}
}
