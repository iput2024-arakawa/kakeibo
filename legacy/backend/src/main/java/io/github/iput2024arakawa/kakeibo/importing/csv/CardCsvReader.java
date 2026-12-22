package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.io.Reader;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.card.CardIssuer;

/** カード会社ごとのCSV読み込み(Strategy)。会社を増やすときは実装クラスを足す。 */
public interface CardCsvReader {

	CardIssuer issuer();

	/** このヘッダー行は自分の担当か */
	boolean supports(List<String> headerRow);

	CsvReadResult read(Reader reader);
}
