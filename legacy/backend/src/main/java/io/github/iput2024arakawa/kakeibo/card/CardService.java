package io.github.iput2024arakawa.kakeibo.card;

import java.time.Clock;
import java.time.LocalDate;
import java.time.YearMonth;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.card.BillingCalculator.BillingPeriod;
import io.github.iput2024arakawa.kakeibo.common.NotFoundException;
import io.github.iput2024arakawa.kakeibo.transaction.Transaction;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionRepository;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
@Transactional
public class CardService {

	public record Billing(String cardId, YearMonth month, LocalDate periodStart, LocalDate periodEnd,
			LocalDate paymentDate, boolean paymentOnWeekend, long confirmedAmount, long provisionalAmount,
			long unmatchedCsvAmount) {
	}

	private final CardRepository cards;
	private final TransactionRepository transactions;
	private final Clock clock;

	public CardService(CardRepository cards, TransactionRepository transactions, Clock clock) {
		this.cards = cards;
		this.transactions = transactions;
		this.clock = clock;
	}

	public List<Card> list() {
		return cards.findAllByOrderByCreatedAtAsc();
	}

	public Card get(String id) {
		return cards.findById(id).orElseThrow(() -> new NotFoundException("カードが見つかりません"));
	}

	public Card create(CardController.CardRequest r) {
		return cards.save(new Card(r.name(), r.issuer(), r.closingDay(), r.paymentDay(), r.paymentMonthOffset(),
				r.last4()));
	}

	public Card update(String id, CardController.CardRequest r) {
		Card card = get(id);
		card.update(r.name(), r.issuer(), r.closingDay(), r.paymentDay(), r.paymentMonthOffset(), r.last4());
		return card;
	}

	/** month が null なら次回の支払い */
	public Billing billing(String cardId, YearMonth month) {
		Card card = get(cardId);
		YearMonth target = month != null ? month
				: BillingCalculator.nextPaymentMonth(LocalDate.now(clock), card.getPaymentDay());
		BillingPeriod period = BillingCalculator.forPaymentMonth(target, card.getClosingDay(), card.getPaymentDay(),
				card.getPaymentMonthOffset());
		List<Transaction> rows = transactions.findByCardIdAndUsedOnBetweenAndDiscardedAtIsNull(cardId,
				period.periodStart(), period.periodEnd());
		return new Billing(cardId, target, period.periodStart(), period.periodEnd(), period.paymentDate(),
				period.paymentOnWeekend(),
				sum(rows, TransactionStatus.CONFIRMED) + sum(rows, TransactionStatus.RESOLVED),
				sum(rows, TransactionStatus.PROVISIONAL),
				sum(rows, TransactionStatus.UNMATCHED_CSV));
	}

	private static long sum(List<Transaction> rows, TransactionStatus status) {
		return rows.stream().filter(t -> t.getStatus() == status).mapToLong(Transaction::getAmount).sum();
	}
}
