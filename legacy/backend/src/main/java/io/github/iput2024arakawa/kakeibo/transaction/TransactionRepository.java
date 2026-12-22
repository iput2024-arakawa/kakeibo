package io.github.iput2024arakawa.kakeibo.transaction;

import java.time.LocalDate;
import java.util.List;

import org.springframework.data.jpa.repository.JpaRepository;

public interface TransactionRepository extends JpaRepository<Transaction, String> {

	List<Transaction> findByDiscardedAtIsNull();

	List<Transaction> findByUsedOnBetweenAndDiscardedAtIsNull(LocalDate from, LocalDate to);

	List<Transaction> findByCardIdAndUsedOnBetweenAndDiscardedAtIsNull(String cardId, LocalDate from, LocalDate to);

	/** 突き合わせ用: 削除済みも含む */
	List<Transaction> findByCardIdAndUsedOnBetween(String cardId, LocalDate from, LocalDate to);

	List<Transaction> findByCategoryIdIsNull();
}
