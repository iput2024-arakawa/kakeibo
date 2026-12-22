package io.github.iput2024arakawa.kakeibo.matching;

import java.text.Normalizer;
import java.util.Locale;
import java.util.regex.Pattern;

/** 店名の表記をそろえる(DBなし) */
public final class ShopNameNormalizer {

	private static final Pattern SPACES = Pattern.compile("\\s+", Pattern.UNICODE_CHARACTER_CLASS);

	private ShopNameNormalizer() {
	}

	public static String normalize(String name) {
		// NFKC: 全角英数・記号は半角に、半角カナは全角になる
		String nfkc = Normalizer.normalize(name, Normalizer.Form.NFKC);
		return SPACES.matcher(nfkc.toUpperCase(Locale.ROOT)).replaceAll("");
	}
}
