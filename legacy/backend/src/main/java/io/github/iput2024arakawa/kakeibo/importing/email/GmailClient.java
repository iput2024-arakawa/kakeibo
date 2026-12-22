package io.github.iput2024arakawa.kakeibo.importing.email;

import java.io.IOException;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import com.google.api.client.googleapis.javanet.GoogleNetHttpTransport;
import com.google.api.client.json.gson.GsonFactory;
import com.google.api.services.gmail.Gmail;
import com.google.api.services.gmail.model.ListMessagesResponse;
import com.google.api.services.gmail.model.Message;
import com.google.api.services.gmail.model.MessagePart;
import com.google.api.services.gmail.model.MessagePartHeader;
import org.springframework.stereotype.Component;
import org.springframework.web.util.HtmlUtils;

@Component
public class GmailClient implements MailSource {

	private static final Pattern CHARSET = Pattern.compile("charset=\"?([A-Za-z0-9._:-]+)", Pattern.CASE_INSENSITIVE);

	private final GoogleOAuthService oauth;

	public GmailClient(GoogleOAuthService oauth) {
		this.oauth = oauth;
	}

	@Override
	public Session open() throws IOException {
		String token = oauth.accessToken();
		try {
			Gmail gmail = new Gmail.Builder(GoogleNetHttpTransport.newTrustedTransport(),
					GsonFactory.getDefaultInstance(),
					request -> request.getHeaders().setAuthorization("Bearer " + token))
					.setApplicationName("kakeibo")
					.build();
			return new GmailSession(gmail);
		}
		catch (GeneralSecurityException e) {
			throw new IOException("TLSの初期化に失敗しました", e);
		}
	}

	private record GmailSession(Gmail gmail) implements Session {

		@Override
		public List<String> search(String query) throws IOException {
			List<String> ids = new ArrayList<>();
			String page = null;
			do {
				ListMessagesResponse response = gmail.users().messages().list("me")
						.setQ(query)
						.setPageToken(page)
						.execute();
				if (response.getMessages() != null) {
					response.getMessages().forEach(m -> ids.add(m.getId()));
				}
				page = response.getNextPageToken();
			}
			while (page != null);
			return ids;
		}

		@Override
		public MailMessage fetch(String id) throws IOException {
			Message message = gmail.users().messages().get("me", id).setFormat("full").execute();
			MessagePart payload = message.getPayload();
			String body = find(payload, "text/plain");
			if (body == null) {
				String html = find(payload, "text/html");
				body = html == null ? "" : HtmlUtils.htmlUnescape(html
						.replaceAll("(?i)<br\\s*/?>|</(p|div|tr|li)>", "\n")
						.replaceAll("<[^>]+>", " "));
			}
			return new MailMessage(id, header(payload, "From"), header(payload, "Subject"), body,
					Instant.ofEpochMilli(message.getInternalDate()));
		}

		private static String find(MessagePart part, String mimeType) {
			if (mimeType.equalsIgnoreCase(part.getMimeType()) && part.getBody() != null
					&& part.getBody().getData() != null) {
				// 日本語メールは ISO-2022-JP のことがあるので、指定の文字コードで読む
				Matcher charset = CHARSET.matcher(header(part, "Content-Type"));
				Charset encoding = charset.find() && Charset.isSupported(charset.group(1))
						? Charset.forName(charset.group(1)) : StandardCharsets.UTF_8;
				return new String(part.getBody().decodeData(), encoding);
			}
			if (part.getParts() != null) {
				for (MessagePart child : part.getParts()) {
					String found = find(child, mimeType);
					if (found != null) {
						return found;
					}
				}
			}
			return null;
		}

		private static String header(MessagePart part, String name) {
			if (part.getHeaders() == null) {
				return "";
			}
			return part.getHeaders().stream()
					.filter(h -> name.equalsIgnoreCase(h.getName()))
					.map(MessagePartHeader::getValue)
					.findFirst()
					.orElse("");
		}
	}
}
