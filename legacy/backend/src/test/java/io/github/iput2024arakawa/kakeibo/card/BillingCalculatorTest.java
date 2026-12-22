package io.github.iput2024arakawa.kakeibo.card;

import static org.assertj.core.api.Assertions.assertThat;

import java.time.LocalDate;
import java.time.YearMonth;

import io.github.iput2024arakawa.kakeibo.card.BillingCalculator.BillingPeriod;
import org.junit.jupiter.api.Test;

class BillingCalculatorTest {

	@Test
	void 月末締め翌月27日払い() {
		BillingPeriod p = BillingCalculator.forPaymentMonth(YearMonth.of(2026, 12), 99, 27, 1);

		assertThat(p.periodStart()).isEqualTo(LocalDate.of(2026, 11, 1));
		assertThat(p.periodEnd()).isEqualTo(LocalDate.of(2026, 11, 30));
		assertThat(p.paymentDate()).isEqualTo(LocalDate.of(2026, 12, 27));
		assertThat(p.paymentOnWeekend()).isTrue();
	}

	@Test
	void 日付の無い月は月末にする() {
		BillingPeriod p = BillingCalculator.forPaymentMonth(YearMonth.of(2027, 4), 30, 31, 2);

		assertThat(p.periodStart()).isEqualTo(LocalDate.of(2027, 1, 31));
		assertThat(p.periodEnd()).isEqualTo(LocalDate.of(2027, 2, 28));
		assertThat(p.paymentDate()).isEqualTo(LocalDate.of(2027, 4, 30));
	}

	@Test
	void 年をまたぐ() {
		BillingPeriod p = BillingCalculator.forPaymentMonth(YearMonth.of(2027, 1), 15, 10, 1);

		assertThat(p.periodStart()).isEqualTo(LocalDate.of(2026, 11, 16));
		assertThat(p.periodEnd()).isEqualTo(LocalDate.of(2026, 12, 15));
	}

	@Test
	void 支払日を過ぎたら翌月が次回() {
		assertThat(BillingCalculator.nextPaymentMonth(LocalDate.of(2026, 12, 27), 27))
				.isEqualTo(YearMonth.of(2026, 12));
		assertThat(BillingCalculator.nextPaymentMonth(LocalDate.of(2026, 12, 28), 27))
				.isEqualTo(YearMonth.of(2027, 1));
	}
}
