package io.github.iput2024arakawa.kakeibo;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.scheduling.annotation.EnableScheduling;

@SpringBootApplication
@EnableScheduling
public class KakeiboApplication {

	public static void main(String[] args) throws IOException {
		// SQLiteは親フォルダを作ってくれないので、起動前に用意する
		String dir = System.getenv("KAKEIBO_DATA_DIR");
		Files.createDirectories(dir != null && !dir.isBlank()
				? Path.of(dir)
				: Path.of(System.getProperty("user.home"), ".kakeibo-dev"));
		SpringApplication.run(KakeiboApplication.class, args);
	}
}
