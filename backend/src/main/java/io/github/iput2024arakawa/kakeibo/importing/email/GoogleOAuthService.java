package io.github.iput2024arakawa.kakeibo.importing.email;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.time.Instant;
import java.util.Base64;
import java.util.Map;

import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import io.github.iput2024arakawa.kakeibo.common.ConflictException;
import io.github.iput2024arakawa.kakeibo.common.SecretStore;
import org.springframework.core.ParameterizedTypeReference;
import org.springframework.http.MediaType;
import org.springframework.stereotype.Service;
import org.springframework.util.LinkedMultiValueMap;
import org.springframework.util.MultiValueMap;
import org.springframework.web.client.HttpClientErrorException;
import org.springframework.web.client.RestClient;
import org.springframework.web.util.UriComponentsBuilder;

/** デスクトップアプリ向けのOAuth 2.0(PKCE)。要求する権限は読み取り専用だけ。 */
@Service
public class GoogleOAuthService {

	private static final String SCOPE = "https://www.googleapis.com/auth/gmail.readonly";
	private static final String AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth";
	private static final String TOKEN_URL = "https://oauth2.googleapis.com/token";

	private static final String CLIENT_ID = "google.client-id";
	private static final String CLIENT_SECRET = "google.client-secret";
	private static final String REFRESH_TOKEN = "google.refresh-token";

	private record Session(String state, String verifier, String redirectUri, Instant expiresAt) {
	}

	private final SecretStore secrets;
	private final RestClient http = RestClient.create();
	private final SecureRandom random = new SecureRandom();
	private Session session;

	public GoogleOAuthService(SecretStore secrets) {
		this.secrets = secrets;
	}

	public void saveCredentials(String clientId, String clientSecret) {
		secrets.put(CLIENT_ID, clientId.strip());
		secrets.put(CLIENT_SECRET, clientSecret.strip());
		secrets.remove(REFRESH_TOKEN);
	}

	public boolean hasCredentials() {
		return secrets.get(CLIENT_ID).isPresent();
	}

	public boolean isConnected() {
		return secrets.get(REFRESH_TOKEN).isPresent();
	}

	public void disconnect() {
		secrets.remove(REFRESH_TOKEN);
	}

	/** @return ブラウザで開く認可画面のURL */
	public synchronized String start(String redirectUri) {
		String clientId = secrets.get(CLIENT_ID)
				.orElseThrow(() -> new BadRequestException("先にクライアントIDとシークレットを保存してください"));
		session = new Session(randomString(), randomString(), redirectUri, Instant.now().plusSeconds(600));
		return UriComponentsBuilder.fromUriString(AUTH_URL)
				.queryParam("client_id", "{clientId}")
				.queryParam("redirect_uri", "{redirectUri}")
				.queryParam("response_type", "code")
				.queryParam("scope", "{scope}")
				.queryParam("code_challenge", challenge(session.verifier()))
				.queryParam("code_challenge_method", "S256")
				.queryParam("state", session.state())
				.queryParam("access_type", "offline")
				.queryParam("prompt", "consent")
				.encode()
				.buildAndExpand(clientId, redirectUri, SCOPE)
				.toUriString();
	}

	public synchronized void complete(String code, String state) {
		if (session == null || !session.state().equals(state) || session.expiresAt().isBefore(Instant.now())) {
			throw new BadRequestException("ログインの有効期限が切れました。もう一度やり直してください");
		}
		MultiValueMap<String, String> form = clientForm();
		form.add("grant_type", "authorization_code");
		form.add("code", code);
		form.add("code_verifier", session.verifier());
		form.add("redirect_uri", session.redirectUri());
		session = null;
		Object refreshToken = token(form).get("refresh_token");
		if (refreshToken == null) {
			throw new BadRequestException("リフレッシュトークンが返りませんでした");
		}
		secrets.put(REFRESH_TOKEN, refreshToken.toString());
	}

	public String accessToken() {
		MultiValueMap<String, String> form = clientForm();
		form.add("grant_type", "refresh_token");
		form.add("refresh_token", secrets.get(REFRESH_TOKEN)
				.orElseThrow(() -> new ConflictException("Gmailに接続していません")));
		try {
			return token(form).get("access_token").toString();
		}
		catch (HttpClientErrorException.BadRequest e) {
			// テストモードでは約7日で失効する
			if (e.getResponseBodyAsString().contains("invalid_grant")) {
				disconnect();
				throw new ConflictException("Gmailの認証が切れました。設定画面から接続し直してください");
			}
			throw e;
		}
	}

	private MultiValueMap<String, String> clientForm() {
		MultiValueMap<String, String> form = new LinkedMultiValueMap<>();
		form.add("client_id", secrets.get(CLIENT_ID).orElseThrow());
		form.add("client_secret", secrets.get(CLIENT_SECRET).orElseThrow());
		return form;
	}

	private Map<String, Object> token(MultiValueMap<String, String> form) {
		return http.post()
				.uri(TOKEN_URL)
				.contentType(MediaType.APPLICATION_FORM_URLENCODED)
				.body(form)
				.retrieve()
				.body(new ParameterizedTypeReference<Map<String, Object>>() {
				});
	}

	private String randomString() {
		byte[] bytes = new byte[32];
		random.nextBytes(bytes);
		return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
	}

	private static String challenge(String verifier) {
		try {
			byte[] hash = MessageDigest.getInstance("SHA-256")
					.digest(verifier.getBytes(StandardCharsets.US_ASCII));
			return Base64.getUrlEncoder().withoutPadding().encodeToString(hash);
		}
		catch (NoSuchAlgorithmException e) {
			throw new IllegalStateException(e);
		}
	}
}
