package io.github.iput2024arakawa.kakeibo.importing.email;

import java.time.Instant;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Entity;
import jakarta.persistence.EnumType;
import jakarta.persistence.Enumerated;
import jakarta.persistence.Table;

@Entity
@Table(name = "email_messages")
public class EmailMessage extends BaseEntity {

	private String gmailMessageId;
	private String cardId;
	private Instant receivedAt;

	@Enumerated(EnumType.STRING)
	private ParseResult parseResult;

	/** 解析に失敗したときだけ残す */
	private String subject;

	protected EmailMessage() {
	}

	EmailMessage(String gmailMessageId, Instant receivedAt) {
		this.gmailMessageId = gmailMessageId;
		this.receivedAt = receivedAt;
	}

	void record(ParseResult result, String cardId, String subject) {
		this.parseResult = result;
		this.cardId = cardId;
		this.subject = result == ParseResult.FAILED ? subject : null;
	}

	public ParseResult getParseResult() {
		return parseResult;
	}
}
