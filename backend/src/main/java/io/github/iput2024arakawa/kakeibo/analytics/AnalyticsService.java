package io.github.iput2024arakawa.kakeibo.analytics;

import java.time.YearMonth;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.settings.SettingsService;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;

/** 集計はSQLを直接書く。要確認の明細と削除済みは含めない。 */
@Service
public class AnalyticsService {

	public record CategoryTotal(String month, String categoryId, long confirmed, long provisional) {
	}

	public record SmallPayment(String categoryId, long count, long total) {
	}

	public record SmallPayments(long threshold, long count, long total, List<SmallPayment> categories) {
	}

	public record MonthlySummary(String month, long confirmed, long provisional, long unreadAlerts,
			long unreadHighAlerts) {
	}

	private final JdbcTemplate jdbc;
	private final SettingsService settings;

	public AnalyticsService(JdbcTemplate jdbc, SettingsService settings) {
		this.jdbc = jdbc;
		this.settings = settings;
	}

	public List<CategoryTotal> categories(YearMonth from, YearMonth to) {
		return jdbc.query("""
				SELECT substr(used_on, 1, 7) AS month,
				       category_id,
				       SUM(CASE WHEN status IN ('CONFIRMED', 'RESOLVED') THEN amount ELSE 0 END) AS confirmed,
				       SUM(CASE WHEN status = 'PROVISIONAL' THEN amount ELSE 0 END) AS provisional
				FROM transactions
				WHERE discarded_at IS NULL
				  AND status IN ('CONFIRMED', 'RESOLVED', 'PROVISIONAL')
				  AND used_on BETWEEN ? AND ?
				GROUP BY month, category_id
				ORDER BY month
				""",
				(rs, i) -> new CategoryTotal(rs.getString("month"), rs.getString("category_id"),
						rs.getLong("confirmed"), rs.getLong("provisional")),
				from.atDay(1).toString(), to.atEndOfMonth().toString());
	}

	public SmallPayments smallPayments(YearMonth month) {
		long threshold = settings.smallPaymentThreshold();
		List<SmallPayment> rows = jdbc.query("""
				SELECT t.category_id, COUNT(*) AS cnt, SUM(t.amount) AS total
				FROM transactions t
				JOIN categories c ON c.id = t.category_id
				WHERE c.is_small_payment_target = 1
				  AND t.discarded_at IS NULL
				  AND t.status IN ('CONFIRMED', 'RESOLVED', 'PROVISIONAL')
				  AND t.amount < ?
				  AND t.used_on BETWEEN ? AND ?
				GROUP BY t.category_id
				ORDER BY total DESC
				""",
				(rs, i) -> new SmallPayment(rs.getString("category_id"), rs.getLong("cnt"), rs.getLong("total")),
				threshold, month.atDay(1).toString(), month.atEndOfMonth().toString());
		return new SmallPayments(threshold, rows.stream().mapToLong(SmallPayment::count).sum(),
				rows.stream().mapToLong(SmallPayment::total).sum(), rows);
	}

	public MonthlySummary monthly(YearMonth month) {
		List<CategoryTotal> totals = categories(month, month);
		Long unread = jdbc.queryForObject("SELECT COUNT(*) FROM alerts WHERE read_at IS NULL", Long.class);
		Long high = jdbc.queryForObject(
				"SELECT COUNT(*) FROM alerts WHERE read_at IS NULL AND severity = 'HIGH'", Long.class);
		return new MonthlySummary(month.toString(), totals.stream().mapToLong(CategoryTotal::confirmed).sum(),
				totals.stream().mapToLong(CategoryTotal::provisional).sum(), unread, high);
	}
}
