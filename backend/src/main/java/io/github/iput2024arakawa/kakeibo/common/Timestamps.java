package io.github.iput2024arakawa.kakeibo.common;

import java.time.Instant;
import java.time.ZoneId;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;

public final class Timestamps {

	public static final ZoneId JAPAN = ZoneId.of("Asia/Tokyo");

	/** 桁数を固定することで、文字列のまま並べ替えても時刻順になる */
	private static final DateTimeFormatter FIXED =
			DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'").withZone(ZoneOffset.UTC);

	private Timestamps() {
	}

	public static String format(Instant instant) {
		return FIXED.format(instant);
	}
}
