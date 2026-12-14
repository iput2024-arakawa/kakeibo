package io.github.iput2024arakawa.kakeibo.common;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.GeneralSecurityException;
import java.security.SecureRandom;
import java.util.Base64;
import java.util.Optional;
import java.util.Properties;

import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * AES-GCMで暗号化してファイルに保存する。
 * 鍵はElectronの safeStorage が守り、起動のたびに環境変数で渡される。
 */
public class EncryptedFileSecretStore implements SecretStore {

	private static final int IV_LENGTH = 12;

	private final Path file;
	private final SecretKeySpec key;
	private final SecureRandom random = new SecureRandom();

	public EncryptedFileSecretStore(Path file, byte[] key) {
		if (key.length != 32) {
			throw new IllegalArgumentException("暗号鍵は32バイトである必要があります");
		}
		this.file = file;
		this.key = new SecretKeySpec(key, "AES");
	}

	@Override
	public synchronized Optional<String> get(String name) {
		String stored = load().getProperty(name);
		return stored == null ? Optional.empty() : Optional.of(decrypt(name, stored));
	}

	@Override
	public synchronized void put(String name, String value) {
		Properties properties = load();
		properties.setProperty(name, encrypt(name, value));
		save(properties);
	}

	@Override
	public synchronized void remove(String name) {
		Properties properties = load();
		properties.remove(name);
		save(properties);
	}

	private Properties load() {
		Properties properties = new Properties();
		if (Files.exists(file)) {
			try (InputStream in = Files.newInputStream(file)) {
				properties.load(in);
			}
			catch (IOException e) {
				throw new UncheckedIOException(e);
			}
		}
		return properties;
	}

	private void save(Properties properties) {
		try {
			Files.createDirectories(file.toAbsolutePath().getParent());
			try (OutputStream out = Files.newOutputStream(file)) {
				properties.store(out, null);
			}
		}
		catch (IOException e) {
			throw new UncheckedIOException(e);
		}
	}

	private String encrypt(String name, String value) {
		try {
			byte[] iv = new byte[IV_LENGTH];
			random.nextBytes(iv);
			byte[] body = cipher(Cipher.ENCRYPT_MODE, name, iv).doFinal(value.getBytes(StandardCharsets.UTF_8));
			byte[] joined = new byte[iv.length + body.length];
			System.arraycopy(iv, 0, joined, 0, iv.length);
			System.arraycopy(body, 0, joined, iv.length, body.length);
			return Base64.getEncoder().encodeToString(joined);
		}
		catch (GeneralSecurityException e) {
			throw new IllegalStateException("秘密情報を暗号化できません", e);
		}
	}

	private String decrypt(String name, String stored) {
		try {
			byte[] joined = Base64.getDecoder().decode(stored);
			byte[] iv = java.util.Arrays.copyOfRange(joined, 0, IV_LENGTH);
			byte[] body = java.util.Arrays.copyOfRange(joined, IV_LENGTH, joined.length);
			return new String(cipher(Cipher.DECRYPT_MODE, name, iv).doFinal(body), StandardCharsets.UTF_8);
		}
		catch (GeneralSecurityException e) {
			throw new IllegalStateException("秘密情報を復号できません。Gmail連携を解除して接続し直してください", e);
		}
	}

	private Cipher cipher(int mode, String name, byte[] iv) throws GeneralSecurityException {
		Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
		cipher.init(mode, key, new GCMParameterSpec(128, iv));
		cipher.updateAAD(name.getBytes(StandardCharsets.UTF_8));
		return cipher;
	}
}
