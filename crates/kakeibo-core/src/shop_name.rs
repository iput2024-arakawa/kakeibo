//! 店名の正規化。
//!
//! 突き合わせやカテゴリ学習のために表記ゆれ(全角/半角、大文字/小文字、空白)を吸収する。

use unicode_normalization::UnicodeNormalization;

/// 店名を正規化する。
///
/// 以下の順で正規化を行う:
/// 1. Unicode NFKC 正規化(全角英数・記号の半角化、半角カナの全角化、全角空白の半角化など)
/// 2. 英字の小文字化
/// 3. 前後の空白を除き、連続する空白を半角スペース 1 つにまとめる
pub fn normalize_shop_name(raw: &str) -> String {
    let nfkc: String = raw.nfkc().collect();
    let lowered = nfkc.to_lowercase();
    lowered.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_fullwidth_alphanumeric_and_case() {
        assert_eq!(normalize_shop_name("ＡＢＣ１２３"), "abc123");
        assert_eq!(
            normalize_shop_name("Ａｍａｚｏｎ．ｃｏ．ｊｐ"),
            "amazon.co.jp"
        );
        assert_eq!(normalize_shop_name("STARBUCKS COFFEE"), "starbucks coffee");
        assert_eq!(normalize_shop_name("McDonald's"), "mcdonald's");
    }

    #[test]
    fn normalizes_halfwidth_katakana_with_voiced_marks() {
        assert_eq!(normalize_shop_name("ｾﾌﾞﾝｲﾚﾌﾞﾝ"), "セブンイレブン");
        assert_eq!(normalize_shop_name("ﾌｧﾐﾘｰﾏｰﾄ"), "ファミリーマート");
        assert_eq!(normalize_shop_name("ﾊﾟﾝ屋 ｺﾝﾋﾞﾆ"), "パン屋 コンビニ");
        assert_eq!(normalize_shop_name("ﾛｰｿﾝｽﾄｱ100"), "ローソンストア100");
    }

    #[test]
    fn trims_and_collapses_fullwidth_and_ascii_whitespace() {
        assert_eq!(normalize_shop_name("　イオン　　モール　"), "イオン モール");
        assert_eq!(
            normalize_shop_name("  Lawson \t\n  Store   100  "),
            "lawson store 100"
        );
        assert_eq!(normalize_shop_name("　 \t \n "), "");
        assert_eq!(normalize_shop_name(""), "");
    }

    #[test]
    fn normalizes_mixed_fullwidth_symbols_and_decomposed_kana() {
        assert_eq!(
            normalize_shop_name("ＳＵＰＥＲ－ＭＡＲＫＥＴ（本店）"),
            "super-market(本店)"
        );
        // NFD の濁点分離(カ + 結合濁点)も NFKC で統合される
        assert_eq!(normalize_shop_name("カ\u{3099}スト"), "ガスト");
    }

    #[test]
    fn produces_same_key_for_equivalent_shop_names() {
        let a = normalize_shop_name("　ＳＥＶＥＮ－ＥＬＥＶＥＮ　ｾﾌﾞﾝｲﾚﾌﾞﾝ　駅前店 ");
        let b = normalize_shop_name("seven-eleven セブンイレブン 駅前店");
        assert_eq!(a, b);
    }
}
