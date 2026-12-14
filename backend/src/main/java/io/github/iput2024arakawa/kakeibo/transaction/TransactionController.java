package io.github.iput2024arakawa.kakeibo.transaction;

import java.time.YearMonth;
import java.util.List;
import java.util.Set;

import io.github.iput2024arakawa.kakeibo.transaction.dto.ManualPaymentRequest;
import io.github.iput2024arakawa.kakeibo.transaction.dto.TransactionResponse;
import jakarta.validation.Valid;
import jakarta.validation.constraints.NotNull;
import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.DeleteMapping;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PatchMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api/transactions")
public class TransactionController {

	/** status は変えられない */
	public record PatchRequest(String categoryId) {
	}

	public record ResolveRequest(@NotNull TransactionService.ResolveAction action) {
	}

	private final TransactionService service;

	public TransactionController(TransactionService service) {
		this.service = service;
	}

	@GetMapping
	List<TransactionResponse> list(@RequestParam(required = false) YearMonth month,
			@RequestParam(required = false) String cardId,
			@RequestParam(required = false) String categoryId,
			@RequestParam(required = false) Set<TransactionStatus> status) {
		return service.list(month, cardId, categoryId, status).stream().map(TransactionResponse::of).toList();
	}

	@PostMapping("/manual")
	@ResponseStatus(HttpStatus.CREATED)
	TransactionResponse createManual(@Valid @RequestBody ManualPaymentRequest request) {
		return TransactionResponse.of(service.createManual(request));
	}

	@PatchMapping("/{id}")
	TransactionResponse patch(@PathVariable String id, @RequestBody PatchRequest request) {
		return TransactionResponse.of(service.changeCategory(id, request.categoryId()));
	}

	@PostMapping("/{id}/resolve")
	TransactionResponse resolve(@PathVariable String id, @Valid @RequestBody ResolveRequest request) {
		return TransactionResponse.of(service.resolve(id, request.action()));
	}

	@DeleteMapping("/{id}")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void delete(@PathVariable String id) {
		service.deleteManual(id);
	}
}
