package io.github.iput2024arakawa.kakeibo.transaction;

import static io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus.CONFIRMED;
import static io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus.PROVISIONAL;
import static io.github.iput2024arakawa.kakeibo.transaction.TransactionStatus.RESOLVED;
import static org.assertj.core.api.Assertions.assertThat;

import java.util.Arrays;

import org.junit.jupiter.api.Test;

class TransactionStatusTest {

	@Test
	void 確定と解決済みからはどこへも進めない() {
		assertThat(Arrays.stream(TransactionStatus.values()))
				.noneMatch(next -> CONFIRMED.canMoveTo(next) || RESOLVED.canMoveTo(next));
	}

	@Test
	void 暫定は直接解決できない() {
		assertThat(PROVISIONAL.canMoveTo(RESOLVED)).isFalse();
	}
}
