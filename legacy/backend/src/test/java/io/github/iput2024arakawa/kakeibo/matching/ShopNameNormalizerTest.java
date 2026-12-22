package io.github.iput2024arakawa.kakeibo.matching;

import static org.assertj.core.api.Assertions.assertThat;

import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.CsvSource;

class ShopNameNormalizerTest {

	@ParameterizedTest
	@CsvSource({
			"ＡＭＡＺＯＮ, AMAZON",
			"ｾﾌﾞﾝｲﾚﾌﾞﾝ, セブンイレブン",
			"Amazon.co.jp, AMAZON.CO.JP",
			"'セブン　イレ ブン', セブンイレブン",
	})
	void 表記をそろえる(String input, String expected) {
		assertThat(ShopNameNormalizer.normalize(input)).isEqualTo(expected);
	}
}
