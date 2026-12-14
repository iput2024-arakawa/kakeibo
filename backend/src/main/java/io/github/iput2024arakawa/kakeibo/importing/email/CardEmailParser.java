package io.github.iput2024arakawa.kakeibo.importing.email;

import java.util.List;

import io.github.iput2024arakawa.kakeibo.card.CardIssuer;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;

/** カード会社ごとのメール解析(Strategy) */
public interface CardEmailParser {

	CardIssuer issuer();

	/** 関係するメールだけを取ってくるためのGmail検索条件 */
	String gmailQuery();

	boolean supports(String from, String subject);

	/** 速報メールなど、記録だけして使わないもの */
	boolean isIgnorable(String subject);

	/** 1通に複数の利用が載ることがある。読み取れなければ空。 */
	List<ParsedUsage> parse(String body);
}
