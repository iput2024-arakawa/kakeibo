package io.github.iput2024arakawa.kakeibo.matching;

import java.time.LocalDate;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Function;
import java.util.stream.Collectors;

/** 突き合わせロジック。DBもSpringも使わない。 */
public final class Matcher {

	/** id は呼び出し側が結果を元の行に戻すためのもの */
	public record Entry(String id, LocalDate usedOn, long amount, String shopRaw) {

		Key key() {
			return new Key(usedOn, amount, ShopNameNormalizer.normalize(shopRaw));
		}
	}

	private record Key(LocalDate usedOn, long amount, String shop) {
	}

	private Matcher() {
	}

	/** (利用日・金額・店名)ごとの件数が一致したグループだけを確定にする */
	public static MatchResult match(List<Entry> provisional, List<Entry> csv) {
		Map<Key, List<Entry>> provisionalGroups = group(provisional);
		Map<Key, List<Entry>> csvGroups = group(csv);

		Set<Key> keys = new LinkedHashSet<>(provisionalGroups.keySet());
		keys.addAll(csvGroups.keySet());

		List<Entry> confirmed = new ArrayList<>();
		List<Entry> provisionalOnly = new ArrayList<>();
		List<Entry> csvOnly = new ArrayList<>();
		List<MatchResult.CountMismatch> mismatches = new ArrayList<>();

		for (Key key : keys) {
			List<Entry> p = provisionalGroups.getOrDefault(key, List.of());
			List<Entry> c = csvGroups.getOrDefault(key, List.of());
			if (c.isEmpty()) {
				provisionalOnly.addAll(p);
			}
			else if (p.isEmpty()) {
				csvOnly.addAll(c);
			}
			else if (p.size() == c.size()) {
				confirmed.addAll(p);
			}
			else {
				mismatches.add(new MatchResult.CountMismatch(p, c));
			}
		}
		return new MatchResult(confirmed, provisionalOnly, csvOnly, mismatches);
	}

	/**
	 * 以前の取り込みで記録済みの分を、CSV側から件数分だけ取り除く。
	 * 期間が重なるCSVを取り込んでも二重登録や誤った不正利用の通知が起きない。
	 */
	public static List<Entry> excludeRecorded(List<Entry> csv, List<Entry> recorded) {
		Map<Key, Long> remaining = recorded.stream()
				.collect(Collectors.groupingBy(Entry::key, Collectors.counting()));
		List<Entry> fresh = new ArrayList<>();
		for (Entry entry : csv) {
			Key key = entry.key();
			long left = remaining.getOrDefault(key, 0L);
			if (left > 0) {
				remaining.put(key, left - 1);
			}
			else {
				fresh.add(entry);
			}
		}
		return fresh;
	}

	private static Map<Key, List<Entry>> group(List<Entry> entries) {
		return entries.stream().collect(
				Collectors.groupingBy(Entry::key, LinkedHashMap::new, Collectors.mapping(Function.identity(),
						Collectors.toList())));
	}
}
