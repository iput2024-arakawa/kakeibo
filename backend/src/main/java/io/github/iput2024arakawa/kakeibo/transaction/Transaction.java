package io.github.iput2024arakawa.kakeibo.transaction;

import java.time.Instant;
import java.time.LocalDate;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import io.github.iput2024arakawa.kakeibo.matching.ShopNameNormalizer;
import jakarta.persistence.Entity;
import jakarta.persistence.EnumType;
import jakarta.persistence.Enumerated;
import jakarta.persistence.Table;

/** status に setter は作らない。状態は意味のあるメソッドでだけ変わる。 */
@Entity
@Table(name = "transactions")
public class Transaction extends BaseEntity {

	private String cardId;
	private LocalDate usedOn;
	private Instant usedAt;
	private long amount;
	private String shopRaw;
	private String shopNormalized;
	private String categoryId;

	@Enumerated(EnumType.STRING)
	private TransactionSource source;

	@Enumerated(EnumType.STRING)
	private TransactionStatus status;

	private String matchedBatchId;
	private String emailMessageId;
	private String csvImportId;
	private Instant discardedAt;

	protected Transaction() {
	}

	private Transaction(String cardId, ParsedUsage usage, TransactionSource source, TransactionStatus status) {
		this.cardId = cardId;
		this.usedOn = usage.usedOn();
		this.usedAt = usage.usedAt();
		this.amount = usage.amount();
		this.shopRaw = usage.shopRaw();
		this.shopNormalized = ShopNameNormalizer.normalize(usage.shopRaw());
		this.source = source;
		this.status = status;
	}

	/** 現金払いは最初から確定 */
	public static Transaction manual(LocalDate usedOn, long amount, String shop) {
		return new Transaction(null, new ParsedUsage(usedOn, null, amount, shop), TransactionSource.MANUAL,
				TransactionStatus.CONFIRMED);
	}

	public static Transaction fromEmail(String cardId, ParsedUsage usage, String emailMessageId) {
		Transaction t = new Transaction(cardId, usage, TransactionSource.EMAIL, TransactionStatus.PROVISIONAL);
		t.emailMessageId = emailMessageId;
		return t;
	}

	/** CSVの行が新しい明細になるのは、相手が見つからなかったときだけ */
	public static Transaction unmatchedCsv(String cardId, ParsedUsage usage, String csvImportId) {
		Transaction t = new Transaction(cardId, usage, TransactionSource.CSV, TransactionStatus.UNMATCHED_CSV);
		t.csvImportId = csvImportId;
		return t;
	}

	public void confirm(String batchId) {
		moveTo(TransactionStatus.CONFIRMED);
		this.matchedBatchId = batchId;
	}

	public void markUnmatched() {
		moveTo(TransactionStatus.UNMATCHED_PROVISIONAL);
	}

	public void resolve() {
		moveTo(TransactionStatus.RESOLVED);
	}

	/** 要確認の「削除」。行は残し、同じCSVが再び取り込まれたときに復活しないようにする */
	public void discard() {
		if (!status.needsReview()) {
			throw new IllegalStateException("削除できるのは要確認の明細だけです");
		}
		this.discardedAt = Instant.now();
	}

	public void attachEmail(String emailMessageId) {
		this.emailMessageId = emailMessageId;
	}

	public void categorize(String categoryId) {
		this.categoryId = categoryId;
	}

	private void moveTo(TransactionStatus next) {
		if (discardedAt != null || !status.canMoveTo(next)) {
			throw new IllegalStateException("状態を " + status + " から " + next + " には変えられません");
		}
		this.status = next;
	}

	public String getCardId() {
		return cardId;
	}

	public LocalDate getUsedOn() {
		return usedOn;
	}

	public Instant getUsedAt() {
		return usedAt;
	}

	public long getAmount() {
		return amount;
	}

	public String getShopRaw() {
		return shopRaw;
	}

	public String getShopNormalized() {
		return shopNormalized;
	}

	public String getCategoryId() {
		return categoryId;
	}

	public TransactionSource getSource() {
		return source;
	}

	public TransactionStatus getStatus() {
		return status;
	}

	public String getMatchedBatchId() {
		return matchedBatchId;
	}

	public String getEmailMessageId() {
		return emailMessageId;
	}

	public Instant getDiscardedAt() {
		return discardedAt;
	}
}
