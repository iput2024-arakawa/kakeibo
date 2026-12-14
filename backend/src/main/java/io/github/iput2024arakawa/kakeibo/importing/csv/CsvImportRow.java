package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.time.LocalDate;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import jakarta.persistence.Entity;
import jakarta.persistence.Table;

@Entity
@Table(name = "csv_import_rows")
public class CsvImportRow extends BaseEntity {

	private String csvImportId;
	private int lineNo;
	private LocalDate usedOn;
	private Long amount;
	private String shopRaw;
	private String error;

	protected CsvImportRow() {
	}

	static CsvImportRow of(String importId, CsvReadResult.Row row) {
		CsvImportRow r = new CsvImportRow();
		r.csvImportId = importId;
		r.lineNo = row.line();
		r.usedOn = row.usage().usedOn();
		r.amount = row.usage().amount();
		r.shopRaw = row.usage().shopRaw();
		return r;
	}

	static CsvImportRow error(String importId, CsvReadResult.RowError error) {
		CsvImportRow r = new CsvImportRow();
		r.csvImportId = importId;
		r.lineNo = error.line();
		r.error = error.message();
		return r;
	}

	ParsedUsage toUsage() {
		return new ParsedUsage(usedOn, null, amount, shopRaw);
	}

	int getLineNo() {
		return lineNo;
	}

	LocalDate getUsedOn() {
		return usedOn;
	}

	String getError() {
		return error;
	}
}
