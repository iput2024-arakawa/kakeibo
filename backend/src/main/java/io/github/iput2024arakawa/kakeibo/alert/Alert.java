package io.github.iput2024arakawa.kakeibo.alert;

import java.time.Instant;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Entity;
import jakarta.persistence.EnumType;
import jakarta.persistence.Enumerated;
import jakarta.persistence.Table;

@Entity
@Table(name = "alerts")
public class Alert extends BaseEntity {

	private String transactionId;

	@Enumerated(EnumType.STRING)
	private AlertType type;

	@Enumerated(EnumType.STRING)
	private AlertSeverity severity;

	private String detail;
	private Instant readAt;

	protected Alert() {
	}

	Alert(String transactionId, AlertType type, AlertSeverity severity, String detail) {
		this.transactionId = transactionId;
		this.type = type;
		this.severity = severity;
		this.detail = detail;
	}

	void markRead() {
		if (readAt == null) {
			readAt = Instant.now();
		}
	}

	public String getTransactionId() {
		return transactionId;
	}

	public AlertType getType() {
		return type;
	}

	public AlertSeverity getSeverity() {
		return severity;
	}

	public String getDetail() {
		return detail;
	}

	public Instant getReadAt() {
		return readAt;
	}
}
