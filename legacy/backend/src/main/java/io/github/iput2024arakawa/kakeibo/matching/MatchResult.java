package io.github.iput2024arakawa.kakeibo.matching;

import java.util.List;

/** 突き合わせの4つの結果 */
public record MatchResult(
		List<Matcher.Entry> confirmed,
		List<Matcher.Entry> provisionalOnly,
		List<Matcher.Entry> csvOnly,
		List<CountMismatch> countMismatches) {

	public record CountMismatch(List<Matcher.Entry> provisional, List<Matcher.Entry> csv) {
	}
}
