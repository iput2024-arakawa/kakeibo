package io.github.iput2024arakawa.kakeibo.common;

import static org.assertj.core.api.Assertions.assertThat;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class EncryptedFileSecretStoreTest {

	@Test
	void 平文で保存せず読み戻せる(@TempDir Path dir) throws IOException {
		Path file = dir.resolve("secrets");
		byte[] key = new byte[32];
		new EncryptedFileSecretStore(file, key).put("token", "dummy-secret-value");

		assertThat(Files.readString(file)).doesNotContain("dummy-secret-value");
		assertThat(new EncryptedFileSecretStore(file, key).get("token")).contains("dummy-secret-value");
	}
}
