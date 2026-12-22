package io.github.iput2024arakawa.kakeibo.card;

import java.time.YearMonth;
import java.util.List;

import jakarta.validation.Valid;
import jakarta.validation.constraints.AssertTrue;
import jakarta.validation.constraints.Max;
import jakarta.validation.constraints.Min;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.NotNull;
import jakarta.validation.constraints.Pattern;

import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api/cards")
public class CardController {

	public record CardRequest(
			@NotBlank String name,
			@NotNull CardIssuer issuer,
			@Min(1) @Max(99) int closingDay,
			@Min(1) @Max(31) int paymentDay,
			@Min(0) @Max(3) int paymentMonthOffset,
			@Pattern(regexp = "\\d{4}|", message = "下4桁は数字4文字です") String last4) {

		@AssertTrue(message = "締め日は1〜31か月末(99)です")
		public boolean isClosingDayValid() {
			return closingDay <= 31 || closingDay == BillingCalculator.END_OF_MONTH;
		}
	}

	public record CardResponse(String id, String name, CardIssuer issuer, int closingDay, int paymentDay,
			int paymentMonthOffset, String last4) {

		static CardResponse of(Card c) {
			return new CardResponse(c.getId(), c.getName(), c.getIssuer(), c.getClosingDay(), c.getPaymentDay(),
					c.getPaymentMonthOffset(), c.getLast4());
		}
	}

	private final CardService service;

	public CardController(CardService service) {
		this.service = service;
	}

	@GetMapping
	List<CardResponse> list() {
		return service.list().stream().map(CardResponse::of).toList();
	}

	@PostMapping
	@ResponseStatus(HttpStatus.CREATED)
	CardResponse create(@Valid @RequestBody CardRequest request) {
		return CardResponse.of(service.create(request));
	}

	@PutMapping("/{id}")
	CardResponse update(@PathVariable String id, @Valid @RequestBody CardRequest request) {
		return CardResponse.of(service.update(id, request));
	}

	@GetMapping("/{id}/billing")
	CardService.Billing billing(@PathVariable String id, @RequestParam(required = false) YearMonth month) {
		return service.billing(id, month);
	}
}
