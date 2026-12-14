package io.github.iput2024arakawa.kakeibo;

import static org.assertj.core.api.Assertions.assertThat;
import static org.mockito.ArgumentMatchers.anyString;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.times;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.multipart;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.put;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;

import com.jayway.jsonpath.JsonPath;
import io.github.iput2024arakawa.kakeibo.importing.email.EmailIngestService;
import io.github.iput2024arakawa.kakeibo.importing.email.MailMessage;
import io.github.iput2024arakawa.kakeibo.importing.email.MailSource;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.http.MediaType;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.mock.web.MockMultipartFile;
import org.springframework.test.context.DynamicPropertyRegistry;
import org.springframework.test.context.DynamicPropertySource;
import org.springframework.test.context.bean.override.mockito.MockitoBean;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.test.web.servlet.request.MockHttpServletRequestBuilder;
import org.springframework.test.web.servlet.request.AbstractMockHttpServletRequestBuilder;

/** 実際のSQLiteを使って、取り込みから突き合わせまでを通す。データはすべて架空。 */
@SpringBootTest(properties = { "kakeibo.api-token=test-token", "kakeibo.watcher.enabled=false",
		"kakeibo.secret-key=" })
@AutoConfigureMockMvc
class ApiFlowTest {

	@DynamicPropertySource
	static void dataDir(DynamicPropertyRegistry registry) throws IOException {
		Path dir = Files.createTempDirectory("kakeibo-test");
		registry.add("kakeibo.data-dir", dir::toString);
	}

	@MockitoBean
	MailSource mailSource;
	@Autowired
	MockMvc mvc;
	@Autowired
	EmailIngestService ingest;
	@Autowired
	JdbcTemplate jdbc;

	String cardId;

	@BeforeEach
	void setUp() throws Exception {
		for (String table : List.of("alerts", "transactions", "email_messages", "csv_import_rows", "csv_imports",
				"cards")) {
			jdbc.update("DELETE FROM " + table);
		}
		String body = send(post("/api/cards").contentType(MediaType.APPLICATION_JSON).content("""
				{"name":"テストカード","issuer":"RAKUTEN","closingDay":99,"paymentDay":27,
				 "paymentMonthOffset":1,"last4":"0000"}
				"""), 201);
		cardId = JsonPath.read(body, "$.id");
	}

	@Test
	void トークンが無ければ拒否する() throws Exception {
		mvc.perform(get("/api/cards")).andExpect(status().isUnauthorized());
		mvc.perform(get("/api/cards").header("X-Kakeibo-Token", "wrong")).andExpect(status().isUnauthorized());
		mvc.perform(get("/%61pi/cards")).andExpect(status().isUnauthorized());
		mvc.perform(get("/api/cards").header("X-Kakeibo-Token", "test-token").with(r -> {
			r.setServerName("evil.example");
			return r;
		})).andExpect(status().isForbidden());
	}

	@Test
	void 現金払いは最初から確定し0円以下は400() throws Exception {
		String body = send(manual(480, "ローソン 駅前"), 201);
		assertThat((String) JsonPath.read(body, "$.status")).isEqualTo("CONFIRMED");
		assertThat((String) JsonPath.read(body, "$.categoryId")).isEqualTo("cat-convenience");

		send(manual(0, "x"), 400);
		send(manual(-1, "x"), 400);
	}

	@Test
	void CSVの取り込みで4通りに分かれる() throws Exception {
		mail("m1", "2026/11/01", "テストストア", 1000);
		mail("m2", "2026/11/02", "ﾋﾄﾘ ﾉﾐ", 200);
		mail("m3", "2026/11/03", "ニカイ", 300);
		mail("m4", "2026/11/03", "ニカイ", 300);

		String preview = send(upload(csv(
				"2026/11/01,テストストア,1000",
				"2026/11/03,ニカイ,300",
				"2026/11/04,シラナイミセ,5000")), 201);
		String importId = JsonPath.read(preview, "$.id");
		assertThat((String) JsonPath.read(preview, "$.cardId")).isEqualTo(cardId);

		String summary = send(post("/api/csv-imports/" + importId + "/confirm"), 200);
		assertThat((Integer) JsonPath.read(summary, "$.confirmed")).isEqualTo(1);
		assertThat((Integer) JsonPath.read(summary, "$.provisionalOnly")).isEqualTo(1);
		assertThat((Integer) JsonPath.read(summary, "$.csvOnly")).isEqualTo(1);
		assertThat((Integer) JsonPath.read(summary, "$.countMismatch")).isEqualTo(1);

		assertThat(statuses()).containsExactlyInAnyOrder("CONFIRMED", "UNMATCHED_PROVISIONAL",
				"UNMATCHED_PROVISIONAL", "UNMATCHED_PROVISIONAL", "UNMATCHED_CSV", "UNMATCHED_CSV");
		assertThat(jdbc.queryForObject("SELECT COUNT(*) FROM alerts WHERE severity = 'HIGH'", Integer.class))
				.isEqualTo(1);
		assertThat(jdbc.queryForObject("SELECT COUNT(*) FROM csv_import_rows", Integer.class)).isZero();

		// 同じCSVは409
		send(upload(csv("2026/11/01,テストストア,1000", "2026/11/03,ニカイ,300", "2026/11/04,シラナイミセ,5000")),
				409);
	}

	@Test
	void 期間が重なるCSVでは二重登録しない() throws Exception {
		mail("m1", "2026/11/01", "テストストア", 1000);
		importCsv("2026/11/01,テストストア,1000", "2026/11/02,シラナイミセ,500");
		importCsv("2026/11/01,テストストア,1000", "2026/11/02,シラナイミセ,500", "2026/11/05,ベツノミセ,700");

		assertThat(statuses()).containsExactlyInAnyOrder("CONFIRMED", "UNMATCHED_CSV", "UNMATCHED_CSV");
	}

	@Test
	void 削除した行は再取り込みで復活しない() throws Exception {
		importCsv("2026/11/02,シラナイミセ,500");
		String id = jdbc.queryForObject("SELECT id FROM transactions", String.class);
		send(resolve(id, "DISCARD"), 200);

		importCsv("2026/11/02,シラナイミセ,500", "2026/11/03,ベツノミセ,700");

		assertThat(jdbc.queryForObject("SELECT COUNT(*) FROM transactions", Integer.class)).isEqualTo(2);
	}

	@Test
	void CSVに遅れて載った利用は確定する() throws Exception {
		mail("m1", "2026/11/30", "ツキマツ", 900);
		mail("m2", "2026/11/01", "テストストア", 1000);
		importCsv("2026/11/01,テストストア,1000", "2026/11/30,ベツノミセ,10");
		importCsv("2026/11/30,ツキマツ,900");

		assertThat(jdbc.queryForList("SELECT status FROM transactions WHERE shop_raw = 'ツキマツ'", String.class))
				.containsExactly("CONFIRMED");
	}

	@Test
	void CSVより後に届いたメールは対応づけて二重にしない() throws Exception {
		importCsv("2026/11/02,テストストア,500");
		mail("late", "2026/11/02", "テストストア", 500);
		mail("late", "2026/11/02", "テストストア", 500);

		assertThat(statuses()).containsExactly("CONFIRMED");
		assertThat(jdbc.queryForObject("SELECT COUNT(*) FROM alerts WHERE read_at IS NULL", Integer.class)).isZero();
	}

	@Test
	void 速報はSKIPPEDで読めないメールは通知する() {
		ingest.ingest(new MailMessage("s1", FROM, "【速報版】カード利用のお知らせ", "", Instant.now()));
		ingest.ingest(new MailMessage("f1", FROM, SUBJECT, "形式が変わった本文", Instant.now()));
		ingest.ingest(new MailMessage("f1", FROM, SUBJECT, "形式が変わった本文", Instant.now()));

		assertThat(jdbc.queryForList("SELECT parse_result FROM email_messages ORDER BY gmail_message_id",
				String.class)).containsExactly("FAILED", "SKIPPED");
		assertThat(jdbc.queryForObject("SELECT COUNT(*) FROM alerts WHERE type = 'PARSE_FAILED'", Integer.class))
				.isEqualTo(1);
	}

	@Test
	void 集計は確定と暫定を分けて要確認を含めない() throws Exception {
		send(manual(480, "ローソン"), 201);
		send(manual(1500, "ローソン"), 201);
		mail("m1", "2026/11/10", "ローソン", 300);
		importCsv("2026/11/20,シラナイミセ,9999");

		String totals = send(get("/api/analytics/categories?from=2026-11&to=2026-11"), 200);
		assertThat((Integer) JsonPath.read(totals, "$[0].confirmed")).isEqualTo(1980);
		assertThat((Integer) JsonPath.read(totals, "$[0].provisional")).isEqualTo(300);

		String small = send(get("/api/analytics/small-payments?month=2026-11"), 200);
		assertThat((Integer) JsonPath.read(small, "$.count")).isEqualTo(2);
		assertThat((Integer) JsonPath.read(small, "$.total")).isEqualTo(780);

		send(put("/api/settings").contentType(MediaType.APPLICATION_JSON)
				.content("{\"smallPaymentThreshold\":400,\"watchFolder\":\"\"}"), 200);
		small = send(get("/api/analytics/small-payments?month=2026-11"), 200);
		assertThat((Integer) JsonPath.read(small, "$.count")).isEqualTo(1);

		String billing = send(get("/api/cards/" + cardId + "/billing?month=2026-12"), 200);
		assertThat((Integer) JsonPath.read(billing, "$.provisionalAmount")).isEqualTo(300);
		assertThat((Integer) JsonPath.read(billing, "$.unmatchedCsvAmount")).isEqualTo(9999);
	}

	@Test
	void 同期を繰り返しても同じメールは一度だけ取り込む() throws Exception {
		MailSource.Session session = mock(MailSource.Session.class);
		when(mailSource.open()).thenReturn(session);
		when(session.search(anyString())).thenReturn(List.of("g1"));
		when(session.fetch("g1")).thenReturn(new MailMessage("g1", FROM, SUBJECT,
				"■利用日: 2026/11/01\n■利用先: テストストア\n■利用金額: 100 円\n", Instant.now()));

		send(post("/api/email/sync"), 200);
		send(post("/api/email/sync"), 200);

		assertThat(statuses()).containsExactly("PROVISIONAL");
		verify(session, times(1)).fetch("g1");
	}

	@Test
	void 確定済みの明細は解決できない() throws Exception {
		String body = send(manual(100, "x"), 201);
		send(resolve(JsonPath.read(body, "$.id"), "CONFIRM"), 409);
		send(resolve("no-such-id", "CONFIRM"), 404);
	}

	private static final String FROM = "info@mail.rakuten-card.co.jp";
	private static final String SUBJECT = "カード利用のお知らせ(本人ご利用分)";

	private void mail(String id, String date, String shop, int amount) {
		ingest.ingest(new MailMessage(id, FROM, SUBJECT,
				"■利用日: " + date + "\n■利用先: " + shop + "\n■利用金額: " + amount + " 円\n", Instant.now()));
	}

	private static String csv(String... rows) {
		List<String> lines = new ArrayList<>();
		lines.add("利用日,利用店名・商品名,利用金額");
		lines.addAll(List.of(rows));
		return String.join("\n", lines);
	}

	private MockHttpServletRequestBuilder manual(int amount, String shop) {
		return post("/api/transactions/manual").contentType(MediaType.APPLICATION_JSON)
				.content("{\"usedOn\":\"2026-11-15\",\"amount\":" + amount + ",\"shop\":\"" + shop + "\"}");
	}

	private static MockHttpServletRequestBuilder resolve(String id, String action) {
		return post("/api/transactions/" + id + "/resolve").contentType(MediaType.APPLICATION_JSON)
				.content("{\"action\":\"" + action + "\"}");
	}

	private static AbstractMockHttpServletRequestBuilder<?> upload(String content) {
		return multipart("/api/csv-imports").file(new MockMultipartFile("file", "statement.csv", "text/csv",
				content.getBytes(StandardCharsets.UTF_8)));
	}

	private void importCsv(String... rows) throws Exception {
		String preview = send(upload(csv(rows)), 201);
		send(post("/api/csv-imports/" + JsonPath.<String>read(preview, "$.id") + "/confirm"), 200);
	}

	private List<String> statuses() {
		return jdbc.queryForList("SELECT status FROM transactions", String.class);
	}

	private String send(AbstractMockHttpServletRequestBuilder<?> request, int expected) throws Exception {
		request.header("X-Kakeibo-Token", "test-token");
		return mvc.perform(request).andExpect(status().is(expected)).andReturn().getResponse()
				.getContentAsString(StandardCharsets.UTF_8);
	}
}
