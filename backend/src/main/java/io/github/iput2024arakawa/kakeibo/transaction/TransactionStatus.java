package io.github.iput2024arakawa.kakeibo.transaction;

/** 明細の状態機械。どこからどこへ進めるかはここだけで決める。 */
public enum TransactionStatus {
	PROVISIONAL,
	CONFIRMED,
	UNMATCHED_PROVISIONAL,
	UNMATCHED_CSV,
	RESOLVED;

	public boolean canMoveTo(TransactionStatus next) {
		return switch (this) {
			case PROVISIONAL -> next == CONFIRMED || next == UNMATCHED_PROVISIONAL;
			// CONFIRMED へ: 後から届いたCSV・メールで相手が見つかった場合
			case UNMATCHED_PROVISIONAL, UNMATCHED_CSV -> next == CONFIRMED || next == RESOLVED;
			case CONFIRMED, RESOLVED -> false;
		};
	}

	public boolean needsReview() {
		return this == UNMATCHED_PROVISIONAL || this == UNMATCHED_CSV;
	}
}
