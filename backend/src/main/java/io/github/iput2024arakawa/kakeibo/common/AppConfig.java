package io.github.iput2024arakawa.kakeibo.common;

import java.nio.file.Path;
import java.time.Clock;
import java.util.Base64;

import org.springframework.beans.factory.annotation.Value;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;

@Configuration
public class AppConfig {

	/** 「今日」は日本時間で数える */
	@Bean
	Clock clock() {
		return Clock.system(Timestamps.JAPAN);
	}

	@Bean
	SecretStore secretStore(@Value("${kakeibo.secret-key}") String key,
			@Value("${kakeibo.data-dir}") String dataDir) {
		if (key.isBlank()) {
			return new InMemorySecretStore();
		}
		return new EncryptedFileSecretStore(Path.of(dataDir, "secrets.properties"), Base64.getDecoder().decode(key));
	}
}
