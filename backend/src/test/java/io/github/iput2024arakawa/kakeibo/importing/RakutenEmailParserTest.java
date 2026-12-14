package io.github.iput2024arakawa.kakeibo.importing;

import static org.assertj.core.api.Assertions.assertThat;

import java.time.Instant;
import java.time.LocalDate;

import io.github.iput2024arakawa.kakeibo.importing.email.RakutenEmailParser;
import org.junit.jupiter.api.Test;

class RakutenEmailParserTest {

	private final RakutenEmailParser parser = new RakutenEmailParser();

	@Test
	void 複数の利用とカンマ入りの金額を読み取る() {
		String body = """
				<架空のメール本文>
				■利用日: 2026/11/01
				■利用先: テストストア
				■利用者: 本人
				■利用金額: 1,280 円
				■利用日：2026/11/02 00:00
				■利用先：サンプル薬局
				■利用金額：300円
				""";

		assertThat(parser.parse(body)).containsExactly(
				new ParsedUsage(LocalDate.of(2026, 11, 1), null, 1280, "テストストア"),
				// 日本時間の0:00はUTCでは前日の15:00。利用日は日本時間で数える
				new ParsedUsage(LocalDate.of(2026, 11, 2), Instant.parse("2026-11-01T15:00:00Z"), 300, "サンプル薬局"));
	}

	@Test
	void 項目が欠けていれば全体を失敗にする() {
		assertThat(parser.parse("■利用日: 2026/11/01\n■利用金額: 100 円")).isEmpty();
	}

	@Test
	void 差出人のドメインで担当を判定する() {
		String subject = "カード利用のお知らせ(本人ご利用分)";
		assertThat(parser.supports("楽天カード <info@mail.rakuten-card.co.jp>", subject)).isTrue();
		assertThat(parser.supports("rakuten-card.co.jp <bad@example.com>", subject)).isFalse();
		assertThat(parser.supports("x@evil-rakuten-card.co.jp", subject)).isFalse();
		assertThat(parser.isIgnorable("【速報版】カード利用のお知らせ")).isTrue();
	}
}
