package io.github.iput2024arakawa.kakeibo.alert;

import java.time.Instant;
import java.util.List;

import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api/alerts")
public class AlertController {

	public record AlertResponse(String id, String transactionId, AlertType type, AlertSeverity severity,
			String detail, Instant createdAt, Instant readAt) {
	}

	private final AlertService service;

	public AlertController(AlertService service) {
		this.service = service;
	}

	@GetMapping
	List<AlertResponse> list(@RequestParam(defaultValue = "false") boolean unread) {
		return service.list(unread).stream()
				.map(a -> new AlertResponse(a.getId(), a.getTransactionId(), a.getType(), a.getSeverity(),
						a.getDetail(), a.getCreatedAt(), a.getReadAt()))
				.toList();
	}

	@PutMapping("/{id}/read")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void read(@PathVariable String id) {
		service.markRead(id);
	}
}
