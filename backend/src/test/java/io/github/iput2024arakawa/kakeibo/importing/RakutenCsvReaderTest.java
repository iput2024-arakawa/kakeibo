package io.github.iput2024arakawa.kakeibo.importing;

import static org.assertj.core.api.Assertions.assertThat;

import java.io.StringReader;
import java.nio.charset.Charset;
import java.time.LocalDate;

import io.github.iput2024arakawa.kakeibo.importing.csv.CsvDecoder;
import io.github.iput2024arakawa.kakeibo.importing.csv.CsvReadResult;
import io.github.iput2024arakawa.kakeibo.importing.csv.RakutenCsvReader;
import org.junit.jupiter.api.Test;

class RakutenCsvReaderTest {

	private static final String CSV = """
			"利用日","利用店名・商品名","利用者","支払方法","利用金額"
			"2026/11/01","テストストア, 本店","本人","1回払い","1280"
			"","現地通貨額の補足","","",""
			"2026/11/31","ありえない日付","本人","1回払い","100"
			"2026/11/02","数字でない","本人","1回払い","abc"
			"2026/11/03","返品","本人","1回払い","-500"
			""";

	@Test
	void 読める行と読めない行を分ける() {
		CsvReadResult result = new RakutenCsvReader().read(new StringReader(CSV));

		assertThat(result.rows()).extracting(CsvReadResult.Row::usage)
				.containsExactly(new ParsedUsage(LocalDate.of(2026, 11, 1), null, 1280, "テストストア, 本店"));
		assertThat(result.errors()).extracting(CsvReadResult.RowError::line).containsExactly(4, 5, 6);
	}

	@Test
	void ShiftJISでもUTF8でも文字化けしない() {
		assertThat(CsvDecoder.decode(CSV.getBytes(Charset.forName("Windows-31J")))).isEqualTo(CSV);
		assertThat(CsvDecoder.decode(("\uFEFF" + CSV).getBytes(java.nio.charset.StandardCharsets.UTF_8)))
				.isEqualTo(CSV);
	}
}
