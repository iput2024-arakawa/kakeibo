package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.Charset;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;

/** UTF-8 と Windows-31J(Shift_JIS)のどちらでも読めるようにする */
public final class CsvDecoder {

	private static final Charset WINDOWS_31J = Charset.forName("Windows-31J");

	private CsvDecoder() {
	}

	public static String decode(byte[] bytes) {
		try {
			String text = StandardCharsets.UTF_8.newDecoder()
					.onMalformedInput(CodingErrorAction.REPORT)
					.onUnmappableCharacter(CodingErrorAction.REPORT)
					.decode(ByteBuffer.wrap(bytes))
					.toString();
			return text.startsWith("\uFEFF") ? text.substring(1) : text;
		}
		catch (CharacterCodingException e) {
			return new String(bytes, WINDOWS_31J);
		}
	}
}
