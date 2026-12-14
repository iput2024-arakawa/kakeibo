package io.github.iput2024arakawa.kakeibo.importing.email;

import java.util.Optional;

import org.springframework.data.jpa.repository.JpaRepository;

public interface EmailMessageRepository extends JpaRepository<EmailMessage, String> {

	Optional<EmailMessage> findByGmailMessageId(String gmailMessageId);
}
