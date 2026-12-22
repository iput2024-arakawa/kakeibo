package io.github.iput2024arakawa.kakeibo.matching;

import static org.assertj.core.api.Assertions.assertThat;

import java.time.LocalDate;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.matching.Matcher.Entry;
import org.junit.jupiter.api.Test;

class MatcherTest {

	private static final LocalDate DAY = LocalDate.of(2026, 11, 5);

	private static Entry entry(String id, String shop) {
		return new Entry(id, DAY, 500, shop);
	}

	@Test
	void 全一致なら全部確定する() {
		MatchResult r = Matcher.match(
				List.of(entry("p1", "テスト商店"), entry("p2", "テスト商店"), entry("p3", "テスト商店")),
				List.of(entry("c1", "テスト商店"), entry("c2", "テスト商店"), entry("c3", "テスト商店")));

		assertThat(r.confirmed()).extracting(Entry::id).containsExactly("p1", "p2", "p3");
		assertThat(r.provisionalOnly()).isEmpty();
		assertThat(r.csvOnly()).isEmpty();
		assertThat(r.countMismatches()).isEmpty();
	}

	@Test
	void CSVに無い暫定は暫定のみになる() {
		MatchResult r = Matcher.match(
				List.of(entry("p1", "A店"), entry("p2", "B店")),
				List.of(entry("c1", "A店")));

		assertThat(r.confirmed()).extracting(Entry::id).containsExactly("p1");
		assertThat(r.provisionalOnly()).extracting(Entry::id).containsExactly("p2");
	}

	@Test
	void メールが無い行はCSVのみになる() {
		MatchResult r = Matcher.match(List.of(), List.of(entry("c1", "A店")));

		assertThat(r.csvOnly()).extracting(Entry::id).containsExactly("c1");
		assertThat(r.confirmed()).isEmpty();
	}

	@Test
	void 件数が違うキーは確定しない() {
		MatchResult r = Matcher.match(
				List.of(entry("p1", "A店"), entry("p2", "A店")),
				List.of(entry("c1", "A店")));

		assertThat(r.confirmed()).isEmpty();
		assertThat(r.countMismatches()).singleElement().satisfies(m -> {
			assertThat(m.provisional()).hasSize(2);
			assertThat(m.csv()).hasSize(1);
		});
	}

	@Test
	void 表記ゆれは正規化して一致する() {
		MatchResult r = Matcher.match(
				List.of(entry("p1", "ｾﾌﾞﾝ ｲﾚﾌﾞﾝ")),
				List.of(entry("c1", "セブンイレブン")));

		assertThat(r.confirmed()).extracting(Entry::id).containsExactly("p1");
	}

	@Test
	void 同日同額でも店名が違えば別のグループ() {
		MatchResult r = Matcher.match(List.of(entry("p1", "A店")), List.of(entry("c1", "B店")));

		assertThat(r.provisionalOnly()).hasSize(1);
		assertThat(r.csvOnly()).hasSize(1);
	}

	@Test
	void 記録済みの件数分だけCSVから除く() {
		List<Entry> fresh = Matcher.excludeRecorded(
				List.of(entry("c1", "A店"), entry("c2", "A店")),
				List.of(entry("t1", "a店")));

		assertThat(fresh).extracting(Entry::id).containsExactly("c2");
	}
}
