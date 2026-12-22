package io.github.iput2024arakawa.kakeibo.settings;

import jakarta.validation.Valid;
import jakarta.validation.constraints.NotNull;
import jakarta.validation.constraints.Positive;

import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api/settings")
public class SettingsController {

	public record Settings(@Positive long smallPaymentThreshold, @NotNull String watchFolder) {
	}

	private final SettingsService service;

	public SettingsController(SettingsService service) {
		this.service = service;
	}

	@GetMapping
	Settings get() {
		return new Settings(service.smallPaymentThreshold(), service.watchFolder());
	}

	@PutMapping
	Settings put(@Valid @RequestBody Settings settings) {
		service.update(settings.smallPaymentThreshold(), settings.watchFolder());
		return get();
	}
}
