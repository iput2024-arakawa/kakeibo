package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.time.Instant;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Entity;
import jakarta.persistence.EnumType;
import jakarta.persistence.Enumerated;
import jakarta.persistence.Table;

@Entity
@Table(name = "csv_imports")
public class CsvImport extends BaseEntity {

	private String cardId;
	private String fileName;
	private String fileHash;
	private int rowCount;

	@Enumerated(EnumType.STRING)
	private CsvImportStatus status;

	private Instant importedAt;

	protected CsvImport() {
	}

	CsvImport(String fileHash) {
		this.fileHash = fileHash;
	}

	void stage(String cardId, String fileName, int rowCount) {
		this.cardId = cardId;
		this.fileName = fileName;
		this.rowCount = rowCount;
		this.status = CsvImportStatus.PENDING;
	}

	void imported(String cardId) {
		this.cardId = cardId;
		this.status = CsvImportStatus.IMPORTED;
		this.importedAt = Instant.now();
	}

	void cancel() {
		this.status = CsvImportStatus.CANCELLED;
	}

	public String getCardId() {
		return cardId;
	}

	public String getFileName() {
		return fileName;
	}

	public int getRowCount() {
		return rowCount;
	}

	public CsvImportStatus getStatus() {
		return status;
	}
}
