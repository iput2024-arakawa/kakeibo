package io.github.iput2024arakawa.kakeibo.common;

import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;

/** 暗号鍵が無いとき(ブラウザでの開発中)用。平文でディスクに書かず、終了すると消える。 */
public class InMemorySecretStore implements SecretStore {

	private final Map<String, String> values = new ConcurrentHashMap<>();

	@Override
	public Optional<String> get(String name) {
		return Optional.ofNullable(values.get(name));
	}

	@Override
	public void put(String name, String value) {
		values.put(name, value);
	}

	@Override
	public void remove(String name) {
		values.remove(name);
	}
}
