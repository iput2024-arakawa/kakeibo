package io.github.iput2024arakawa.kakeibo.common;

import java.util.Optional;

/** OAuthトークンなどの秘密情報の置き場所 */
public interface SecretStore {

	Optional<String> get(String name);

	void put(String name, String value);

	void remove(String name);
}
