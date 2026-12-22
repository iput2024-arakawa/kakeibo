package io.github.iput2024arakawa.kakeibo.importing.email;

import java.time.Instant;

/** 解析のために一時的に持つだけで、本文は保存しない */
public record MailMessage(String id, String from, String subject, String body, Instant receivedAt) {
}
