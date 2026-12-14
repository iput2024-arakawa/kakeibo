package io.github.iput2024arakawa.kakeibo.transaction.dto;

import java.time.LocalDate;

import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.NotNull;
import jakarta.validation.constraints.Positive;

/** status と source はサーバーが決めるので受け取らない */
public record ManualPaymentRequest(
		@NotNull LocalDate usedOn,
		@NotNull @Positive Long amount,
		@NotBlank String shop,
		String categoryId) {
}
