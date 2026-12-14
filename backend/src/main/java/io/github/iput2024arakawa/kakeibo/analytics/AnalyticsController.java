package io.github.iput2024arakawa.kakeibo.analytics;

import java.time.Clock;
import java.time.YearMonth;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api")
public class AnalyticsController {

	private final AnalyticsService service;
	private final Clock clock;

	public AnalyticsController(AnalyticsService service, Clock clock) {
		this.service = service;
		this.clock = clock;
	}

	@GetMapping("/summary/monthly")
	AnalyticsService.MonthlySummary monthly(@RequestParam(required = false) YearMonth month) {
		return service.monthly(month != null ? month : YearMonth.now(clock));
	}

	@GetMapping("/analytics/categories")
	List<AnalyticsService.CategoryTotal> categories(@RequestParam YearMonth from, @RequestParam YearMonth to) {
		if (from.isAfter(to)) {
			throw new BadRequestException("from は to 以前にしてください");
		}
		return service.categories(from, to);
	}

	@GetMapping("/analytics/small-payments")
	AnalyticsService.SmallPayments smallPayments(@RequestParam(required = false) YearMonth month) {
		return service.smallPayments(month != null ? month : YearMonth.now(clock));
	}
}
