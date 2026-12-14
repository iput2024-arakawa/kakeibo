package io.github.iput2024arakawa.kakeibo.importing.email;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

@Component
public class EmailSyncJob {

	private static final Logger log = LoggerFactory.getLogger(EmailSyncJob.class);

	private final GoogleOAuthService oauth;
	private final EmailSyncService sync;

	public EmailSyncJob(GoogleOAuthService oauth, EmailSyncService sync) {
		this.oauth = oauth;
		this.sync = sync;
	}

	@Scheduled(initialDelayString = "PT30S", fixedDelayString = "${kakeibo.email.sync-interval}")
	void run() {
		if (!oauth.isConnected()) {
			return;
		}
		try {
			sync.sync();
		}
		catch (RuntimeException e) {
			// 例外の中身には個人情報が入り得るので、種類だけを記録する
			log.warn("Gmailの定期取り込みに失敗しました: {}", e.getClass().getSimpleName());
		}
	}
}
