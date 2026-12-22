package io.github.iput2024arakawa.kakeibo.importing.email;

import java.io.IOException;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.card.CardRepository;
import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import org.springframework.http.HttpStatus;
import org.springframework.stereotype.Service;
import org.springframework.web.server.ResponseStatusException;

@Service
public class EmailSyncService {

	public record SyncResult(int checked, int usages) {
	}

	private final MailSource source;
	private final EmailIngestService ingest;
	private final CardRepository cards;
	private final List<CardEmailParser> parsers;

	public EmailSyncService(MailSource source, EmailIngestService ingest, CardRepository cards,
			List<CardEmailParser> parsers) {
		this.source = source;
		this.ingest = ingest;
		this.cards = cards;
		this.parsers = parsers;
	}

	/** 手動と定期実行が重ならないようにする。通信はトランザクションの外で行う。 */
	public synchronized SyncResult sync() {
		List<CardEmailParser> active = parsers.stream()
				.filter(p -> !cards.findByIssuer(p.issuer()).isEmpty())
				.toList();
		if (active.isEmpty()) {
			throw new BadRequestException("先にメール取り込みに対応したカード(楽天)を登録してください");
		}
		int checked = 0;
		int usages = 0;
		try {
			MailSource.Session session = source.open();
			for (CardEmailParser parser : active) {
				// 古い順に処理する
				for (String id : session.search(parser.gmailQuery()).reversed()) {
					if (!ingest.isDone(id)) {
						usages += ingest.ingest(session.fetch(id));
						checked++;
					}
				}
			}
		}
		catch (IOException e) {
			throw new ResponseStatusException(HttpStatus.BAD_GATEWAY, "Gmailから取得できませんでした", e);
		}
		return new SyncResult(checked, usages);
	}
}
