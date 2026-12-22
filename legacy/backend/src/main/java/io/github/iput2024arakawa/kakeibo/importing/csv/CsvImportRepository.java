package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.util.List;
import java.util.Optional;

import org.springframework.data.jpa.repository.JpaRepository;

public interface CsvImportRepository extends JpaRepository<CsvImport, String> {

	Optional<CsvImport> findByFileHash(String fileHash);

	List<CsvImport> findByStatusOrderByCreatedAtAsc(CsvImportStatus status);
}
