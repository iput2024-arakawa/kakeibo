package io.github.iput2024arakawa.kakeibo.alert;

import java.util.Comparator;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.common.NotFoundException;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
@Transactional
public class AlertService {

	private final AlertRepository alerts;

	public AlertService(AlertRepository alerts) {
		this.alerts = alerts;
	}

	public void raise(String transactionId, AlertType type, AlertSeverity severity, String detail) {
		alerts.save(new Alert(transactionId, type, severity, detail));
	}

	/** 緊急度の高いものを先頭にする */
	public List<Alert> list(boolean unreadOnly) {
		List<Alert> found = unreadOnly ? alerts.findByReadAtIsNullOrderByCreatedAtDesc()
				: alerts.findAllByOrderByCreatedAtDesc();
		return found.stream().sorted(Comparator.comparing(Alert::getSeverity)).toList();
	}

	public void markRead(String id) {
		alerts.findById(id).orElseThrow(() -> new NotFoundException("アラートが見つかりません")).markRead();
	}

	public void markReadByTransaction(String transactionId) {
		alerts.findByTransactionId(transactionId).forEach(Alert::markRead);
	}
}
