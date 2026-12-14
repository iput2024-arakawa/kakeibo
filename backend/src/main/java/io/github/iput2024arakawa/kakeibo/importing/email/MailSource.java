package io.github.iput2024arakawa.kakeibo.importing.email;

import java.io.IOException;
import java.util.List;

/** メールの取得元。テストでは偽物に差し替える。 */
public interface MailSource {

	Session open() throws IOException;

	interface Session {

		/** @return 新しい順のメッセージID */
		List<String> search(String query) throws IOException;

		MailMessage fetch(String id) throws IOException;
	}
}
