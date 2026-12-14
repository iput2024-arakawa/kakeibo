package io.github.iput2024arakawa.kakeibo.transaction.dto;

import java.time.Instant;
import java.time.LocalDate;

import io.github.iput2024arakawa.kakeibo.transaction.Transaction;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionSource;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus;

public record TransactionResponse(String id, String cardId, LocalDate usedOn, Instant usedAt, long amount,
		String shopRaw, String shopNormalized, String categoryId, TransactionSource source, TransactionStatus status) {

	public static TransactionResponse of(Transaction t) {
		return new TransactionResponse(t.getId(), t.getCardId(), t.getUsedOn(), t.getUsedAt(), t.getAmount(),
				t.getShopRaw(), t.getShopNormalized(), t.getCategoryId(), t.getSource(), t.getStatus());
	}
}
