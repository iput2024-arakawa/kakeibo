package io.github.iput2024arakawa.kakeibo.transaction;

import java.time.YearMonth;
import java.util.Comparator;
import java.util.List;
import java.util.Set;

import io.github.iput2024arakawa.kakeibo.alert.AlertService;
import io.github.iput2024arakawa.kakeibo.category.CategoryService;
import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import io.github.iput2024arakawa.kakeibo.common.NotFoundException;
import io.github.iput2024arakawa.kakeibo.transaction.dto.ManualPaymentRequest;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
@Transactional
public class TransactionService {

	public enum ResolveAction {
		CONFIRM,
		DISCARD
	}

	private final TransactionRepository transactions;
	private final CategoryService categories;
	private final AlertService alerts;

	public TransactionService(TransactionRepository transactions, CategoryService categories, AlertService alerts) {
		this.transactions = transactions;
		this.categories = categories;
		this.alerts = alerts;
	}

	public List<Transaction> list(YearMonth month, String cardId, String categoryId, Set<TransactionStatus> statuses) {
		List<Transaction> rows = month == null
				? transactions.findByDiscardedAtIsNull()
				: transactions.findByUsedOnBetweenAndDiscardedAtIsNull(month.atDay(1), month.atEndOfMonth());
		return rows.stream()
				// "cash" は現金払い、"none" は未分類
				.filter(t -> cardId == null || cardId.isBlank()
						|| (cardId.equals("cash") ? t.getCardId() == null : cardId.equals(t.getCardId())))
				.filter(t -> categoryId == null || categoryId.isBlank()
						|| (categoryId.equals("none") ? t.getCategoryId() == null
								: categoryId.equals(t.getCategoryId())))
				.filter(t -> statuses == null || statuses.isEmpty() || statuses.contains(t.getStatus()))
				.sorted(Comparator.comparing(Transaction::getUsedOn).thenComparing(Transaction::getCreatedAt)
						.reversed())
				.toList();
	}

	public Transaction createManual(ManualPaymentRequest request) {
		Transaction t = Transaction.manual(request.usedOn(), request.amount(), request.shop().strip());
		if (request.categoryId() != null && !request.categoryId().isBlank()) {
			categories.require(request.categoryId());
			t.categorize(request.categoryId());
		}
		else {
			t.categorize(categories.classify(t.getShopNormalized()));
		}
		return transactions.save(t);
	}

	public Transaction changeCategory(String id, String categoryId) {
		Transaction t = get(id);
		if (categoryId == null || categoryId.isBlank()) {
			t.categorize(null);
		}
		else {
			categories.require(categoryId);
			t.categorize(categoryId);
		}
		return t;
	}

	public Transaction resolve(String id, ResolveAction action) {
		Transaction t = get(id);
		if (action == ResolveAction.CONFIRM) {
			t.resolve();
		}
		else {
			t.discard();
		}
		alerts.markReadByTransaction(id);
		return t;
	}

	/** 打ち間違いを直せるように、手入力した現金払いだけは削除できる */
	public void deleteManual(String id) {
		Transaction t = get(id);
		if (t.getSource() != TransactionSource.MANUAL) {
			throw new BadRequestException("削除できるのは手入力の明細だけです");
		}
		transactions.delete(t);
	}

	private Transaction get(String id) {
		return transactions.findById(id)
				.filter(t -> t.getDiscardedAt() == null)
				.orElseThrow(() -> new NotFoundException("明細が見つかりません"));
	}
}
