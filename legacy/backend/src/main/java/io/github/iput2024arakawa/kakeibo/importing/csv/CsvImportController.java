package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.io.IOException;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.matching.MatchingService;
import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;
import org.springframework.web.multipart.MultipartFile;

@RestController
@RequestMapping("/api/csv-imports")
public class CsvImportController {

	private final CsvImportService service;

	public CsvImportController(CsvImportService service) {
		this.service = service;
	}

	@GetMapping
	List<CsvImportService.Preview> pending() {
		return service.pending();
	}

	@PostMapping
	@ResponseStatus(HttpStatus.CREATED)
	CsvImportService.Preview upload(@RequestParam MultipartFile file,
			@RequestParam(required = false) String cardId) throws IOException {
		String name = file.getOriginalFilename() == null ? "statement.csv" : file.getOriginalFilename();
		return service.stage(name, file.getBytes(), cardId);
	}

	@PostMapping("/{id}/confirm")
	MatchingService.Summary confirm(@PathVariable String id, @RequestParam(required = false) String cardId) {
		return service.confirm(id, cardId);
	}

	@PostMapping("/{id}/cancel")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void cancel(@PathVariable String id) {
		service.cancel(id);
	}
}
