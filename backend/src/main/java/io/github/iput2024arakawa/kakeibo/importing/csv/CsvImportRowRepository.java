package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.util.List;

import org.springframework.data.jpa.repository.JpaRepository;

public interface CsvImportRowRepository extends JpaRepository<CsvImportRow, String> {

	List<CsvImportRow> findByCsvImportIdOrderByLineNoAsc(String csvImportId);

	void deleteByCsvImportId(String csvImportId);
}
