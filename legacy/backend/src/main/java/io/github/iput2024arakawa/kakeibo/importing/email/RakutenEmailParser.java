package io.github.iput2024arakawa.kakeibo.importing.email;

import java.time.DateTimeException;
import java.time.LocalDate;
import java.time.LocalTime;
import java.time.format.DateTimeFormatter;
import java.time.format.ResolverStyle;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import io.github.iput2024arakawa.kakeibo.card.CardIssuer;
import io.github.iput2024arakawa.kakeibo.common.Timestamps;
import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;
import org.springframework.stereotype.Component;

/** 楽天カードの「カード利用のお知らせ」 */
@Component
public class RakutenEmailParser implements CardEmailParser {

	private static final String SENDER_DOMAIN = "rakuten-card.co.jp";
	private static final Pattern DATE = Pattern.compile(
			"利用日(?:時)?[ \\t　]*[:：][ \\t　]*(\\d{4}/\\d{1,2}/\\d{1,2})(?:[ \\t　]+(\\d{1,2}:\\d{2}))?");
	private static final Pattern SHOP = Pattern.compile("利用(?:先|店名)[ \\t　]*[:：][ \\t　]*([^\\r\\n]+)");
	private static final Pattern AMOUNT = Pattern.compile("利用金額[ \\t　]*[:：][ \\t　]*([0-9,]+)[ \\t　]*円");
	private static final DateTimeFormatter DATE_FORMAT =
			DateTimeFormatter.ofPattern("uuuu/M/d").withResolverStyle(ResolverStyle.STRICT);
	private static final DateTimeFormatter TIME_FORMAT = DateTimeFormatter.ofPattern("H:mm");

	@Override
	public CardIssuer issuer() {
		return CardIssuer.RAKUTEN;
	}

	@Override
	public String gmailQuery() {
		return "from:" + SENDER_DOMAIN + " subject:カード利用のお知らせ newer_than:90d";
	}

	@Override
	public boolean supports(String from, String subject) {
		// 表示名ではなく実際のアドレスのドメインで判定する(なりすまし対策)
		String address = from.substring(from.lastIndexOf('<') + 1).replace(">", "").strip().toLowerCase(Locale.ROOT);
		String domain = address.substring(address.lastIndexOf('@') + 1);
		return (domain.equals(SENDER_DOMAIN) || domain.endsWith("." + SENDER_DOMAIN))
				&& subject.contains("利用のお知らせ");
	}

	@Override
	public boolean isIgnorable(String subject) {
		return subject.contains("速報");
	}

	@Override
	public List<ParsedUsage> parse(String body) {
		List<MatchedDate> dates = new ArrayList<>();
		Matcher date = DATE.matcher(body);
		while (date.find()) {
			dates.add(new MatchedDate(date.start(), date.group(1), date.group(2)));
		}

		List<ParsedUsage> usages = new ArrayList<>();
		for (int i = 0; i < dates.size(); i++) {
			int end = i + 1 < dates.size() ? dates.get(i + 1).start() : body.length();
			String block = body.substring(dates.get(i).start(), end);
			Matcher shop = SHOP.matcher(block);
			Matcher amount = AMOUNT.matcher(block);
			// 一部だけ取り込むと漏れに気づけないので、1件でも欠けたら全体を失敗にする
			if (!shop.find() || !amount.find()) {
				return List.of();
			}
			try {
				LocalDate usedOn = LocalDate.parse(dates.get(i).date(), DATE_FORMAT);
				String time = dates.get(i).time();
				long value = Long.parseLong(amount.group(1).replace(",", ""));
				if (value <= 0) {
					return List.of();
				}
				usages.add(new ParsedUsage(usedOn,
						time == null ? null
								: usedOn.atTime(LocalTime.parse(time, TIME_FORMAT)).atZone(Timestamps.JAPAN).toInstant(),
						value, shop.group(1).strip()));
			}
			catch (DateTimeException | NumberFormatException e) {
				return List.of();
			}
		}
		return usages;
	}

	private record MatchedDate(int start, String date, String time) {
	}
}
