package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.io.StringReader;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.LocalDate;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;

import com.opencsv.CSVReader;
import io.github.iput2024arakawa.kakeibo.card.Card;
import io.github.iput2024arakawa.kakeibo.card.CardRepository;
import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import io.github.iput2024arakawa.kakeibo.common.ConflictException;
import io.github.iput2024arakawa.kakeibo.common.NotFoundException;
import io.github.iput2024arakawa.kakeibo.matching.MatchingService;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
@Transactional
public class CsvImportService {

	public record Preview(String id, String cardId, String fileName, int rowCount, LocalDate periodStart,
			LocalDate periodEnd, List<CsvReadResult.RowError> errors) {
	}

	private final CsvImportRepository imports;
	private final CsvImportRowRepository rows;
	private final CardRepository cards;
	private final MatchingService matching;
	private final List<CardCsvReader> readers;

	public CsvImportService(CsvImportRepository imports, CsvImportRowRepository rows, CardRepository cards,
			MatchingService matching, List<CardCsvReader> readers) {
		this.imports = imports;
		this.rows = rows;
		this.cards = cards;
		this.matching = matching;
		this.readers = readers;
	}

	/** 画面から選んだCSVを仮登録する。取り込み済み・仮登録中の同じ内容は409。 */
	public Preview stage(String fileName, byte[] content, String cardId) {
		String hash = sha256(content);
		CsvImport existing = imports.findByFileHash(hash).orElse(null);
		if (existing != null && existing.getStatus() != CsvImportStatus.CANCELLED) {
			throw new ConflictException(existing.getStatus() == CsvImportStatus.IMPORTED
					? "このCSVは取り込み済みです" : "このCSVは仮登録済みです");
		}
		return save(existing != null ? existing : new CsvImport(hash), fileName, content, cardId);
	}

	/** フォルダ監視用。一度でも見た内容(取り消したものを含む)は無視する。 */
	public Optional<Preview> stageIfNew(String fileName, byte[] content) {
		String hash = sha256(content);
		if (imports.findByFileHash(hash).isPresent()) {
			return Optional.empty();
		}
		return Optional.of(save(new CsvImport(hash), fileName, content, null));
	}

	@Transactional(readOnly = true)
	public List<Preview> pending() {
		return imports.findByStatusOrderByCreatedAtAsc(CsvImportStatus.PENDING).stream()
				.map(this::preview)
				.toList();
	}

	/** 取り込みと突き合わせは1つのトランザクション。途中で失敗したら全部元に戻る。 */
	public MatchingService.Summary confirm(String id, String cardId) {
		CsvImport csvImport = requirePending(id);
		String target = cardId != null && !cardId.isBlank() ? cardId : csvImport.getCardId();
		if (target == null) {
			throw new BadRequestException("どのカードのCSVか選んでください");
		}
		Card card = cards.findById(target).orElseThrow(() -> new BadRequestException("カードがありません"));
		MatchingService.Summary summary = matching.reconcile(card.getId(), id,
				rows.findByCsvImportIdOrderByLineNoAsc(id).stream()
						.filter(r -> r.getError() == null)
						.map(CsvImportRow::toUsage)
						.toList());
		csvImport.imported(card.getId());
		rows.deleteByCsvImportId(id);
		return summary;
	}

	public void cancel(String id) {
		requirePending(id).cancel();
		rows.deleteByCsvImportId(id);
	}

	private Preview save(CsvImport csvImport, String fileName, byte[] content, String cardId) {
		String text = CsvDecoder.decode(content);
		List<String> header = header(text);
		CardCsvReader reader = readers.stream()
				.filter(r -> r.supports(header))
				.findFirst()
				.orElseThrow(() -> new BadRequestException("対応していないCSVの形式です"));
		CsvReadResult result = reader.read(new StringReader(text));
		if (result.rows().isEmpty()) {
			throw new BadRequestException("取り込める行がありません");
		}

		String card = cardId != null && !cardId.isBlank() ? cardId : null;
		if (card == null) {
			// その会社のカードが1枚だけなら自動で決まる。それ以外は確認画面で選んでもらう
			List<Card> candidates = cards.findByIssuer(reader.issuer());
			card = candidates.size() == 1 ? candidates.getFirst().getId() : null;
		}
		else if (!cards.existsById(card)) {
			throw new BadRequestException("カードがありません");
		}

		csvImport.stage(card, fileName, result.rows().size());
		CsvImport saved = imports.save(csvImport);
		result.rows().forEach(r -> rows.save(CsvImportRow.of(saved.getId(), r)));
		result.errors().forEach(e -> rows.save(CsvImportRow.error(saved.getId(), e)));
		return preview(saved);
	}

	private Preview preview(CsvImport csvImport) {
		List<CsvImportRow> all = rows.findByCsvImportIdOrderByLineNoAsc(csvImport.getId());
		List<LocalDate> dates = all.stream().map(CsvImportRow::getUsedOn).filter(d -> d != null).sorted().toList();
		return new Preview(csvImport.getId(), csvImport.getCardId(), csvImport.getFileName(), csvImport.getRowCount(),
				dates.isEmpty() ? null : dates.getFirst(),
				dates.isEmpty() ? null : dates.getLast(),
				all.stream().filter(r -> r.getError() != null)
						.map(r -> new CsvReadResult.RowError(r.getLineNo(), r.getError()))
						.toList());
	}

	private CsvImport requirePending(String id) {
		CsvImport csvImport = imports.findById(id)
				.orElseThrow(() -> new NotFoundException("仮登録が見つかりません"));
		if (csvImport.getStatus() != CsvImportStatus.PENDING) {
			throw new ConflictException("この仮登録は処理済みです");
		}
		return csvImport;
	}

	private static List<String> header(String text) {
		try (CSVReader csv = new CSVReader(new StringReader(text))) {
			String[] first = csv.readNext();
			return first == null ? List.of() : List.of(first).stream().map(String::strip).toList();
		}
		catch (Exception e) {
			throw new BadRequestException("CSVの形式が壊れています");
		}
	}

	private static String sha256(byte[] content) {
		try {
			return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(content));
		}
		catch (NoSuchAlgorithmException e) {
			throw new IllegalStateException(e);
		}
	}
}
