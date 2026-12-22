package io.github.iput2024arakawa.kakeibo.settings;

import java.nio.file.Path;
import java.time.Instant;
import java.util.Optional;

import io.github.iput2024arakawa.kakeibo.common.Timestamps;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;

/** キーと値だけの表なので JdbcTemplate で扱う */
@Service
public class SettingsService {

	private static final String THRESHOLD = "small_payment_threshold";
	private static final String WATCH_FOLDER = "watch_folder";

	private final JdbcTemplate jdbc;

	public SettingsService(JdbcTemplate jdbc) {
		this.jdbc = jdbc;
	}

	public long smallPaymentThreshold() {
		return Long.parseLong(get(THRESHOLD).orElse("1000"));
	}

	/** 空文字は「監視しない」 */
	public String watchFolder() {
		return get(WATCH_FOLDER).orElse("");
	}

	public Optional<Path> watchFolderPath() {
		String folder = watchFolder().strip();
		if (folder.isEmpty()) {
			return Optional.empty();
		}
		if (folder.equals("~") || folder.startsWith("~/")) {
			folder = System.getProperty("user.home") + folder.substring(1);
		}
		return Optional.of(Path.of(folder));
	}

	public void update(long threshold, String watchFolder) {
		put(THRESHOLD, Long.toString(threshold));
		put(WATCH_FOLDER, watchFolder.strip());
	}

	private Optional<String> get(String key) {
		return jdbc.queryForList("SELECT value FROM app_settings WHERE key = ?", String.class, key).stream()
				.findFirst();
	}

	private void put(String key, String value) {
		jdbc.update("""
				INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?)
				ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at
				""", key, value, Timestamps.format(Instant.now()));
	}
}
