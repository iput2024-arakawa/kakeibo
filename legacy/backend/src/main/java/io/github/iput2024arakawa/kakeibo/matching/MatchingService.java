package io.github.iput2024arakawa.kakeibo.matching;

import java.time.LocalDate;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import io.github.iput2024arakawa.kakeibo.alert.AlertService;
import io.github.iput2024arakawa.kakeibo.alert.AlertSeverity;
import io.github.iput2024arakawa.kakeibo.alert.AlertType;
import io.github.iput2024arakawa.kakeibo.category.CategoryService;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import io.github.iput2024arakawa.kakeibo.transaction.Transaction;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionRepository;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionSource;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Propagation;
import org.springframework.transaction.annotation.Transactional;

/** 突き合わせの結果をDBに保存する。明細を CONFIRMED にするのはこのクラスだけ。 */
@Service
public class MatchingService {

	public record Summary(int confirmed, int provisionalOnly, int csvOnly, int countMismatch, int alreadyRecorded) {
	}

	private final TransactionRepository transactions;
	private final CategoryService categories;
	private final AlertService alerts;

	public MatchingService(TransactionRepository transactions, CategoryService categories, AlertService alerts) {
		this.transactions = transactions;
		this.categories = categories;
		this.alerts = alerts;
	}

	/** CSVの取り込みと同じトランザクションで実行する */
	@Transactional(propagation = Propagation.MANDATORY)
	public Summary reconcile(String cardId, String csvImportId, List<ParsedUsage> csvRows) {
		if (csvRows.isEmpty()) {
			return new Summary(0, 0, 0, 0, 0);
		}
		LocalDate from = csvRows.stream().map(ParsedUsage::usedOn).min(LocalDate::compareTo).orElseThrow();
		LocalDate to = csvRows.stream().map(ParsedUsage::usedOn).max(LocalDate::compareTo).orElseThrow();
		List<Transaction> existing = transactions.findByCardIdAndUsedOnBetween(cardId, from, to);

		Map<String, ParsedUsage> usages = new HashMap<>();
		List<Matcher.Entry> csv = new ArrayList<>();
		for (int i = 0; i < csvRows.size(); i++) {
			ParsedUsage u = csvRows.get(i);
			usages.put("csv-" + i, u);
			csv.add(new Matcher.Entry("csv-" + i, u.usedOn(), u.amount(), u.shopRaw()));
		}

		List<Matcher.Entry> fresh = Matcher.excludeRecorded(csv,
				existing.stream().filter(MatchingService::isRecorded).map(MatchingService::entry).toList());
		int alreadyRecorded = csv.size() - fresh.size();

		Map<String, Transaction> byId = new HashMap<>();
		existing.forEach(t -> byId.put(t.getId(), t));

		MatchResult first = Matcher.match(candidates(existing, TransactionStatus.PROVISIONAL), fresh);
		// 以前「CSVに無い」とされた暫定データが、後のCSVに載ることがある(反映の遅れ)
		MatchResult late = Matcher.match(candidates(existing, TransactionStatus.UNMATCHED_PROVISIONAL),
				first.csvOnly());

		String batchId = UUID.randomUUID().toString();
		List<Matcher.Entry> confirmed = new ArrayList<>(first.confirmed());
		confirmed.addAll(late.confirmed());
		for (Matcher.Entry e : confirmed) {
			byId.get(e.id()).confirm(batchId);
			alerts.markReadByTransaction(e.id());
		}

		for (Matcher.Entry e : first.provisionalOnly()) {
			byId.get(e.id()).markUnmatched();
			alerts.raise(e.id(), AlertType.UNMATCHED_PROVISIONAL, AlertSeverity.NORMAL, null);
		}

		for (Matcher.Entry e : late.csvOnly()) {
			Transaction saved = saveCsvRow(cardId, usages.get(e.id()), csvImportId);
			alerts.raise(saved.getId(), AlertType.UNMATCHED_CSV, AlertSeverity.HIGH, null);
		}

		List<MatchResult.CountMismatch> mismatches = new ArrayList<>(first.countMismatches());
		mismatches.addAll(late.countMismatches());
		for (MatchResult.CountMismatch mismatch : mismatches) {
			String detail = "メール" + mismatch.provisional().size() + "件 / CSV" + mismatch.csv().size() + "件";
			for (Matcher.Entry e : mismatch.provisional()) {
				Transaction t = byId.get(e.id());
				if (t.getStatus() == TransactionStatus.PROVISIONAL) {
					t.markUnmatched();
					alerts.raise(t.getId(), AlertType.COUNT_MISMATCH, AlertSeverity.NORMAL, detail);
				}
			}
			for (Matcher.Entry e : mismatch.csv()) {
				Transaction saved = saveCsvRow(cardId, usages.get(e.id()), csvImportId);
				alerts.raise(saved.getId(), AlertType.COUNT_MISMATCH, AlertSeverity.NORMAL, detail);
			}
		}

		return new Summary(confirmed.size(), first.provisionalOnly().size(), late.csvOnly().size(), mismatches.size(),
				alreadyRecorded);
	}

	/**
	 * CSVの取り込みより後にメールが届いた場合。同じ利用のCSV行があれば、新しい行を作らず対応づける。
	 *
	 * @return 対応づけたら true
	 */
	@Transactional(propagation = Propagation.MANDATORY)
	public boolean absorbLateEmail(String cardId, ParsedUsage usage, String emailMessageId) {
		String shop = ShopNameNormalizer.normalize(usage.shopRaw());
		List<Transaction> sameKey = transactions.findByCardIdAndUsedOnBetween(cardId, usage.usedOn(), usage.usedOn())
				.stream()
				.filter(t -> t.getAmount() == usage.amount() && t.getShopNormalized().equals(shop))
				.toList();
		// メール由来の行が既にあるときは件数の話になるので、通常の暫定データとして扱う
		if (sameKey.stream().anyMatch(t -> t.getSource() == TransactionSource.EMAIL)) {
			return false;
		}
		for (Transaction t : sameKey) {
			if (t.getSource() == TransactionSource.CSV && t.getEmailMessageId() == null) {
				t.attachEmail(emailMessageId);
				if (t.getStatus() == TransactionStatus.UNMATCHED_CSV && t.getDiscardedAt() == null) {
					t.confirm(UUID.randomUUID().toString());
					alerts.markReadByTransaction(t.getId());
				}
				return true;
			}
		}
		return false;
	}

	private Transaction saveCsvRow(String cardId, ParsedUsage usage, String csvImportId) {
		Transaction t = Transaction.unmatchedCsv(cardId, usage, csvImportId);
		t.categorize(categories.classify(t.getShopNormalized()));
		return transactions.save(t);
	}

	/** 以前のCSVで数え済み、またはユーザーが確定した行 */
	private static boolean isRecorded(Transaction t) {
		return t.getSource() == TransactionSource.CSV || t.getMatchedBatchId() != null
				|| t.getStatus() == TransactionStatus.RESOLVED;
	}

	private static List<Matcher.Entry> candidates(List<Transaction> rows, TransactionStatus status) {
		return rows.stream()
				.filter(t -> t.getSource() == TransactionSource.EMAIL && t.getStatus() == status
						&& t.getDiscardedAt() == null)
				.map(MatchingService::entry)
				.toList();
	}

	private static Matcher.Entry entry(Transaction t) {
		return new Matcher.Entry(t.getId(), t.getUsedOn(), t.getAmount(), t.getShopRaw());
	}
}
