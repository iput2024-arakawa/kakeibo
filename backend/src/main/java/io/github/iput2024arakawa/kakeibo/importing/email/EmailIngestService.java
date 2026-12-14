package io.github.iput2024arakawa.kakeibo.importing.email;

import java.util.List;
import java.util.regex.Pattern;

import io.github.iput2024arakawa.kakeibo.alert.AlertService;
import io.github.iput2024arakawa.kakeibo.alert.AlertSeverity;
import io.github.iput2024arakawa.kakeibo.alert.AlertType;
import io.github.iput2024arakawa.kakeibo.card.Card;
import io.github.iput2024arakawa.kakeibo.card.CardRepository;
import io.github.iput2024arakawa.kakeibo.category.CategoryService;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import io.github.iput2024arakawa.kakeibo.matching.MatchingService;
import io.github.iput2024arakawa.kakeibo.transaction.Transaction;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionRepository;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

/** メール1通分を保存する。1通ごとに短いトランザクションにする。 */
@Service
public class EmailIngestService {

	private final EmailMessageRepository messages;
	private final CardRepository cards;
	private final TransactionRepository transactions;
	private final CategoryService categories;
	private final MatchingService matching;
	private final AlertService alerts;
	private final List<CardEmailParser> parsers;

	public EmailIngestService(EmailMessageRepository messages, CardRepository cards,
			TransactionRepository transactions, CategoryService categories, MatchingService matching,
			AlertService alerts, List<CardEmailParser> parsers) {
		this.messages = messages;
		this.cards = cards;
		this.transactions = transactions;
		this.categories = categories;
		this.matching = matching;
		this.alerts = alerts;
		this.parsers = parsers;
	}

	/** 解析に失敗したメールは次回もう一度試す */
	@Transactional(readOnly = true)
	public boolean isDone(String gmailMessageId) {
		return messages.findByGmailMessageId(gmailMessageId)
				.map(m -> m.getParseResult() != ParseResult.FAILED)
				.orElse(false);
	}

	/** @return 追加または対応づけた利用の件数 */
	@Transactional
	public int ingest(MailMessage mail) {
		EmailMessage record = messages.findByGmailMessageId(mail.id()).orElse(null);
		if (record != null && record.getParseResult() != ParseResult.FAILED) {
			return 0;
		}
		boolean firstTime = record == null;
		if (record == null) {
			record = new EmailMessage(mail.id(), mail.receivedAt());
		}

		CardEmailParser parser = parsers.stream()
				.filter(p -> p.supports(mail.from(), mail.subject()))
				.findFirst()
				.orElse(null);
		if (parser == null || parser.isIgnorable(mail.subject())) {
			record.record(ParseResult.SKIPPED, null, null);
			messages.save(record);
			return 0;
		}

		List<ParsedUsage> usages = parser.parse(mail.body());
		Card card = findCard(parser, mail.body());
		if (usages.isEmpty() || card == null) {
			record.record(ParseResult.FAILED, card == null ? null : card.getId(), mail.subject());
			messages.save(record);
			if (firstTime) {
				String reason = card == null ? "どのカードか特定できません" : "本文を読み取れません";
				alerts.raise(null, AlertType.PARSE_FAILED, AlertSeverity.NORMAL, reason + ": " + mail.subject());
			}
			return 0;
		}

		record.record(ParseResult.SUCCESS, card.getId(), null);
		String emailId = messages.save(record).getId();
		for (ParsedUsage usage : usages) {
			if (!matching.absorbLateEmail(card.getId(), usage, emailId)) {
				Transaction t = Transaction.fromEmail(card.getId(), usage, emailId);
				t.categorize(categories.classify(t.getShopNormalized()));
				transactions.save(t);
			}
		}
		return usages.size();
	}

	/** 同じ会社のカードが複数あるときは、本文の下4桁で見分ける */
	private Card findCard(CardEmailParser parser, String body) {
		List<Card> candidates = cards.findByIssuer(parser.issuer());
		if (candidates.size() == 1) {
			return candidates.getFirst();
		}
		List<Card> matched = candidates.stream()
				.filter(c -> c.getLast4() != null && Pattern
						.compile("(?:下4桁|下４桁|\\*{2,})[^0-9\\r\\n]{0,10}" + c.getLast4())
						.matcher(body)
						.find())
				.toList();
		return matched.size() == 1 ? matched.getFirst() : null;
	}
}
