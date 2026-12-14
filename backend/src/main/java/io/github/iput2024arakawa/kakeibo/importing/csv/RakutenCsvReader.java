package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.io.IOException;
import java.io.Reader;
import java.time.DateTimeException;
import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.time.format.ResolverStyle;
import java.util.ArrayList;
import java.util.List;

import com.opencsv.CSVParserBuilder;
import com.opencsv.CSVReader;
import com.opencsv.CSVReaderBuilder;
import com.opencsv.exceptions.CsvValidationException;
import io.github.iput2024arakawa.kakeibo.card.CardIssuer;
import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import org.springframework.stereotype.Component;

/** 楽天カード(楽天e-NAVI)の利用明細CSV */
@Component
public class RakutenCsvReader implements CardCsvReader {

	private static final String DATE = "利用日";
	private static final String SHOP = "利用店名・商品名";
	private static final String AMOUNT = "利用金額";
	private static final DateTimeFormatter DATE_FORMAT =
			DateTimeFormatter.ofPattern("uuuu/M/d").withResolverStyle(ResolverStyle.STRICT);

	@Override
	public CardIssuer issuer() {
		return CardIssuer.RAKUTEN;
	}

	@Override
	public boolean supports(List<String> headerRow) {
		return headerRow.containsAll(List.of(DATE, SHOP, AMOUNT));
	}

	@Override
	public CsvReadResult read(Reader reader) {
		List<CsvReadResult.Row> rows = new ArrayList<>();
		List<CsvReadResult.RowError> errors = new ArrayList<>();
		// 店名の中の \ をエスケープ文字として扱わない
		try (CSVReader csv = new CSVReaderBuilder(reader)
				.withCSVParser(new CSVParserBuilder().withEscapeChar('\0').build())
				.build()) {
			String[] header = csv.readNext();
			if (header == null) {
				return new CsvReadResult(rows, errors);
			}
			List<String> names = List.of(header);
			int dateColumn = names.indexOf(DATE);
			int shopColumn = names.indexOf(SHOP);
			int amountColumn = names.indexOf(AMOUNT);

			String[] cells;
			int line = 1;
			while ((cells = csv.readNext()) != null) {
				line++;
				String date = cell(cells, dateColumn);
				String shop = cell(cells, shopColumn);
				String amount = cell(cells, amountColumn).replace(",", "");
				// 日付も金額も無い行は補足情報(海外利用のレートなど)なので読み飛ばす
				if (date.isEmpty() && amount.isEmpty()) {
					continue;
				}
				LocalDate usedOn;
				try {
					usedOn = LocalDate.parse(date, DATE_FORMAT);
				}
				catch (DateTimeException e) {
					errors.add(new CsvReadResult.RowError(line, "利用日が読めません"));
					continue;
				}
				if (!amount.matches("-?\\d{1,12}")) {
					errors.add(new CsvReadResult.RowError(line, "金額が数字ではありません"));
					continue;
				}
				long value = Long.parseLong(amount);
				if (value <= 0) {
					errors.add(new CsvReadResult.RowError(line, "0円以下の行(返金など)は対象外です"));
					continue;
				}
				if (shop.isEmpty()) {
					errors.add(new CsvReadResult.RowError(line, "店名がありません"));
					continue;
				}
				rows.add(new CsvReadResult.Row(line, new ParsedUsage(usedOn, null, value, shop)));
			}
		}
		catch (IOException | CsvValidationException e) {
			throw new BadRequestException("CSVの形式が壊れています");
		}
		return new CsvReadResult(rows, errors);
	}

	private static String cell(String[] cells, int index) {
		return index < cells.length ? cells[index].strip() : "";
	}
}
