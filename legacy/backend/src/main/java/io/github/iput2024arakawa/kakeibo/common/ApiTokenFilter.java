package io.github.iput2024arakawa.kakeibo.common;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Set;
import java.util.UUID;
import java.util.regex.Pattern;

import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;

import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Component;
import org.springframework.web.filter.OncePerRequestFilter;

/**
 * 起動時に決めたトークンを持たないリクエストを拒否する。
 * 画面の静的ファイルとOAuthの戻り先だけを例外にする(それ以外はすべて拒否が既定)。
 */
@Component
public class ApiTokenFilter extends OncePerRequestFilter {

	public static final String HEADER = "X-Kakeibo-Token";

	private static final Set<String> LOCAL_HOSTS = Set.of("127.0.0.1", "localhost");
	private static final Set<String> PUBLIC_PATHS =
			Set.of("/", "/index.html", "/favicon.ico", "/api/email/oauth/callback");
	private static final Pattern ASSET = Pattern.compile("/assets/[A-Za-z0-9_-][A-Za-z0-9._-]*");

	private final byte[] token;

	public ApiTokenFilter(@Value("${kakeibo.api-token}") String configured) {
		String value = configured.isBlank() ? UUID.randomUUID().toString() : configured;
		this.token = value.getBytes(StandardCharsets.UTF_8);
	}

	@Override
	protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response, FilterChain chain)
			throws ServletException, IOException {
		// DNSリバインディング対策: ローカル以外の名前でのアクセスは受け付けない
		if (!LOCAL_HOSTS.contains(request.getServerName())) {
			response.sendError(HttpServletResponse.SC_FORBIDDEN);
			return;
		}
		String path = request.getRequestURI();
		if (!PUBLIC_PATHS.contains(path) && !ASSET.matcher(path).matches() && !hasToken(request)) {
			response.sendError(HttpServletResponse.SC_UNAUTHORIZED);
			return;
		}
		chain.doFilter(request, response);
	}

	private boolean hasToken(HttpServletRequest request) {
		String given = request.getHeader(HEADER);
		return given != null && MessageDigest.isEqual(token, given.getBytes(StandardCharsets.UTF_8));
	}
}
