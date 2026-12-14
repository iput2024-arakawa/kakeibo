package io.github.iput2024arakawa.kakeibo.importing.email;

import jakarta.servlet.http.HttpServletRequest;
import jakarta.validation.Valid;
import jakarta.validation.constraints.NotBlank;

import org.springframework.http.HttpStatus;
import org.springframework.http.MediaType;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.DeleteMapping;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;
import org.springframework.web.server.ResponseStatusException;

@RestController
@RequestMapping("/api/email")
public class EmailController {

	public record Status(boolean hasCredentials, boolean connected) {
	}

	public record Credentials(@NotBlank String clientId, @NotBlank String clientSecret) {
	}

	public record AuthUrl(String url) {
	}

	private final GoogleOAuthService oauth;
	private final EmailSyncService sync;

	public EmailController(GoogleOAuthService oauth, EmailSyncService sync) {
		this.oauth = oauth;
		this.sync = sync;
	}

	@GetMapping("/status")
	Status status() {
		return new Status(oauth.hasCredentials(), oauth.isConnected());
	}

	@PutMapping("/credentials")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void credentials(@Valid @RequestBody Credentials credentials) {
		oauth.saveCredentials(credentials.clientId(), credentials.clientSecret());
	}

	@PostMapping("/oauth/start")
	AuthUrl start(HttpServletRequest request) {
		return new AuthUrl(
				oauth.start("http://127.0.0.1:" + request.getLocalPort() + "/api/email/oauth/callback"));
	}

	/** Googleから戻るのでトークン認証の対象外。state の照合で守る。 */
	@GetMapping("/oauth/callback")
	ResponseEntity<String> callback(@RequestParam(required = false) String code,
			@RequestParam(required = false) String state) {
		String message = "Gmailに接続しました。この画面は閉じてかまいません。";
		HttpStatus status = HttpStatus.OK;
		try {
			if (code == null) {
				message = "接続をキャンセルしました。";
			}
			else {
				oauth.complete(code, state);
			}
		}
		catch (ResponseStatusException e) {
			message = e.getReason();
			status = HttpStatus.BAD_REQUEST;
		}
		return ResponseEntity.status(status)
				.contentType(MediaType.parseMediaType("text/plain;charset=UTF-8"))
				.body(message);
	}

	@DeleteMapping("/connection")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void disconnect() {
		oauth.disconnect();
	}

	@PostMapping("/sync")
	EmailSyncService.SyncResult sync() {
		return sync.sync();
	}
}
