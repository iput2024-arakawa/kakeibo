package io.github.iput2024arakawa.kakeibo.importing.csv;

import static java.nio.file.StandardWatchEventKinds.ENTRY_CREATE;
import static java.nio.file.StandardWatchEventKinds.ENTRY_MODIFY;
import static java.nio.file.StandardWatchEventKinds.OVERFLOW;

import java.io.IOException;
import java.nio.file.DirectoryStream;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.WatchEvent;
import java.nio.file.WatchKey;
import java.nio.file.WatchService;
import java.time.Duration;
import java.time.Instant;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.TimeUnit;

import io.github.iput2024arakawa.kakeibo.settings.SettingsService;
import jakarta.annotation.PreDestroy;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.autoconfigure.condition.ConditionalOnBooleanProperty;
import org.springframework.boot.context.event.ApplicationReadyEvent;
import org.springframework.context.event.EventListener;
import org.springframework.stereotype.Component;
import org.springframework.web.server.ResponseStatusException;

/** 監視フォルダに置かれたCSVを仮登録する。取り込みはユーザーの確認後。 */
@Component
@ConditionalOnBooleanProperty("kakeibo.watcher.enabled")
public class DownloadsWatcher {

	private static final Logger log = LoggerFactory.getLogger(DownloadsWatcher.class);
	/** この時間サイズが変わらなければ書き込みが終わったとみなす */
	private static final Duration STABLE = Duration.ofSeconds(3);
	private static final long MAX_BYTES = 5 * 1024 * 1024;

	private record Pending(long size, Instant since) {
	}

	private final CsvImportService imports;
	private final SettingsService settings;
	private final Map<Path, Pending> pending = new HashMap<>();
	private Thread thread;

	public DownloadsWatcher(CsvImportService imports, SettingsService settings) {
		this.imports = imports;
		this.settings = settings;
	}

	@EventListener(ApplicationReadyEvent.class)
	void start() {
		thread = Thread.ofPlatform().daemon().name("downloads-watcher").start(this::run);
	}

	@PreDestroy
	void stop() throws InterruptedException {
		if (thread != null) {
			thread.interrupt();
			thread.join(2000);
		}
	}

	private void run() {
		Path watching = null;
		WatchService watcher = null;
		try {
			while (!Thread.currentThread().isInterrupted()) {
				// 設定でフォルダが変わったら登録し直す
				Path folder = settings.watchFolderPath().filter(Files::isDirectory).orElse(null);
				if (folder == null ? watching != null : !folder.equals(watching)) {
					if (watcher != null) {
						watcher.close();
						watcher = null;
					}
					pending.clear();
					watching = folder;
					if (folder != null) {
						watcher = FileSystems.getDefault().newWatchService();
						folder.register(watcher, ENTRY_CREATE, ENTRY_MODIFY);
						// 起動していない間に置かれたCSVも拾う
						scan(folder);
					}
				}
				if (watcher == null) {
					Thread.sleep(2000);
					continue;
				}
				WatchKey key = watcher.poll(1, TimeUnit.SECONDS);
				if (key != null) {
					for (WatchEvent<?> event : key.pollEvents()) {
						if (event.kind() == OVERFLOW) {
							scan(watching);
						}
						else {
							offer(watching.resolve((Path) event.context()));
						}
					}
					if (!key.reset()) {
						watching = null;
					}
				}
				ingestStableFiles();
			}
		}
		catch (InterruptedException e) {
			Thread.currentThread().interrupt();
		}
		catch (IOException e) {
			log.warn("フォルダ監視を停止しました: {}", e.getClass().getSimpleName());
		}
		finally {
			if (watcher != null) {
				try {
					watcher.close();
				}
				catch (IOException ignored) {
					// 終了中なので何もしない
				}
			}
		}
	}

	private void scan(Path folder) {
		try (DirectoryStream<Path> files = Files.newDirectoryStream(folder)) {
			files.forEach(this::offer);
		}
		catch (IOException e) {
			log.warn("監視フォルダを読めません: {}", e.getClass().getSimpleName());
		}
	}

	/** ダウンロード中の仮の名前(.crdownload など)は対象にしない */
	private void offer(Path file) {
		if (file.getFileName().toString().toLowerCase(Locale.ROOT).endsWith(".csv")) {
			pending.putIfAbsent(file, new Pending(-1, Instant.now()));
		}
	}

	private void ingestStableFiles() {
		Iterator<Map.Entry<Path, Pending>> iterator = pending.entrySet().iterator();
		while (iterator.hasNext()) {
			Map.Entry<Path, Pending> entry = iterator.next();
			Path file = entry.getKey();
			try {
				long size = Files.size(file);
				if (size != entry.getValue().size()) {
					entry.setValue(new Pending(size, Instant.now()));
				}
				else if (Duration.between(entry.getValue().since(), Instant.now()).compareTo(STABLE) >= 0) {
					iterator.remove();
					if (size > 0 && size <= MAX_BYTES && Files.isRegularFile(file)) {
						imports.stageIfNew(file.getFileName().toString(), Files.readAllBytes(file));
					}
				}
			}
			catch (ResponseStatusException e) {
				// カードの明細ではないCSVは黙って無視する
			}
			catch (IOException e) {
				iterator.remove();
			}
			catch (RuntimeException e) {
				log.warn("CSVの仮登録に失敗しました: {}", e.getClass().getSimpleName());
			}
		}
	}
}
