//! カード会社ごとの利用通知メール解析と MIME 本文取り出し(DB 非依存)。
//!
//! どのカード会社のメールも実物の送信元・件名・本文形式は未確認のため、
//! 会社ごとの解析を `CardEmailParser` トレイトで分離し、
//! 送信元ドメイン・件名キーワード・本文項目名の候補を会社ごとに 1 か所の定数に集約している。
//!
//! セキュリティ上の決まりとして、エラーメッセージにメール本文・金額・店名を含めない。

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone};
use encoding_rs::Encoding;
use regex::Regex;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use crate::card::CardIssuer;
use crate::error::{KakeiboError, Result};
use crate::expense::{MAX_EXPENSE_AMOUNT, MAX_SHOP_NAME_LEN, MIN_EXPENSE_AMOUNT};
use crate::time::{jst_offset, now_jst};

/// 利用通知メールから取り出した 1 件の利用明細。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEmailUsage {
    pub used_on: NaiveDate,
    /// 本文に利用時刻が含まれる場合は日本時間(+09:00)の日時。日付のみの場合は `None`。
    pub used_at: Option<DateTime<FixedOffset>>,
    pub amount: i64,
    pub shop_name: String,
}

/// Gmail API (`users.messages.get?format=full`) のメッセージ応答。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailMessage {
    pub id: String,
    #[serde(default)]
    pub internal_date: Option<String>,
    #[serde(default)]
    pub payload: Option<GmailMessagePart>,
}

/// Gmail API の MIME パート。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailMessagePart {
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub headers: Option<Vec<GmailHeader>>,
    #[serde(default)]
    pub body: Option<GmailMessageBody>,
    #[serde(default)]
    pub parts: Option<Vec<GmailMessagePart>>,
}

/// Gmail API のメールヘッダー。
#[derive(Debug, Clone, Deserialize)]
pub struct GmailHeader {
    pub name: String,
    pub value: String,
}

/// Gmail API のパート本文(base64url)。
#[derive(Debug, Clone, Deserialize)]
pub struct GmailMessageBody {
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default)]
    pub data: Option<String>,
}

/// Gmail API の応答から取り出したメールのヘッダーと平文本文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedEmail {
    pub gmail_message_id: String,
    pub from_address: String,
    pub subject: String,
    pub received_at: DateTime<FixedOffset>,
    pub body: String,
}

/// カード会社ごとのメール判定・解析ルールの定数仕様(実物未確認)。
pub struct EmailParserSpec {
    pub issuer: CardIssuer,
    /// 許可する送信元ドメイン(完全一致またはサブドメイン一致)。
    pub sender_domains: &'static [&'static str],
    /// 利用通知メールと判定する件名キーワード(いずれか一致)。
    pub subject_keywords: &'static [&'static str],
    /// 取り込み対象外として無視する件名キーワード(いずれか一致)。
    pub ignorable_subject_keywords: &'static [&'static str],
    /// Gmail 検索クエリ用の送信元条件。
    pub gmail_query_part: &'static str,
    /// 本文中の利用日・利用日時を表す項目名候補(長い語を先に置く)。
    pub date_labels: &'static [&'static str],
    /// 本文中の利用先・店名を表す項目名候補(長い語を先に置く)。
    pub shop_labels: &'static [&'static str],
    /// 本文中の利用金額を表す項目名候補(長い語を先に置く)。
    pub amount_labels: &'static [&'static str],
}

/// 楽天カードの利用通知メール想定仕様(実物未確認)。
pub const RAKUTEN_EMAIL_SPEC: EmailParserSpec = EmailParserSpec {
    issuer: CardIssuer::Rakuten,
    sender_domains: &["mail.rakuten-card.co.jp", "rakuten-card.co.jp"],
    subject_keywords: &["カード利用のお知らせ", "利用のお知らせ"],
    ignorable_subject_keywords: &["速報"],
    gmail_query_part: "(from:mail.rakuten-card.co.jp OR from:rakuten-card.co.jp)",
    date_labels: &["利用日時", "ご利用日時", "利用日", "ご利用日"],
    shop_labels: &["利用店名", "ご利用店名", "利用先", "ご利用先"],
    amount_labels: &["利用金額", "ご利用金額"],
};

/// 三井住友カード(Vpass / Amazon Mastercard)の利用通知メール想定仕様(実物未確認)。
pub const VPASS_EMAIL_SPEC: EmailParserSpec = EmailParserSpec {
    issuer: CardIssuer::AmazonMastercard,
    sender_domains: &["contact.vpass.ne.jp", "vpass.ne.jp"],
    subject_keywords: &["ご利用のお知らせ", "利用のお知らせ"],
    ignorable_subject_keywords: &[],
    gmail_query_part: "(from:contact.vpass.ne.jp OR from:vpass.ne.jp)",
    date_labels: &["ご利用日時", "利用日時", "ご利用日", "利用日"],
    shop_labels: &["ご利用店名", "利用店名", "ご利用先", "利用先", "加盟店名"],
    amount_labels: &["ご利用金額", "利用金額"],
};

/// JCB の利用通知メール想定仕様(実物未確認)。
pub const JCB_EMAIL_SPEC: EmailParserSpec = EmailParserSpec {
    issuer: CardIssuer::Jcb,
    sender_domains: &["qa.jcb.co.jp", "jcb.co.jp"],
    subject_keywords: &["カードご利用のお知らせ", "ご利用のお知らせ"],
    ignorable_subject_keywords: &[],
    gmail_query_part: "(from:qa.jcb.co.jp OR from:jcb.co.jp)",
    date_labels: &["ご利用日時", "利用日時", "ご利用日", "利用日"],
    shop_labels: &["ご利用店名", "利用店名", "ご利用先", "利用先", "加盟店名"],
    amount_labels: &["ご利用金額", "利用金額"],
};

/// ペイディの利用通知メール想定仕様(実物未確認)。
pub const PAIDY_EMAIL_SPEC: EmailParserSpec = EmailParserSpec {
    issuer: CardIssuer::Paidy,
    sender_domains: &["paidy.com"],
    subject_keywords: &["ご利用", "お支払い"],
    ignorable_subject_keywords: &[],
    gmail_query_part: "from:paidy.com",
    date_labels: &["ご利用日時", "ご利用日", "利用日", "お支払い日", "決済日"],
    shop_labels: &["ご利用店舗", "ご利用先", "加盟店", "販売店", "ストア"],
    amount_labels: &["ご利用金額", "利用金額", "お支払い金額", "合計金額", "金額"],
};

/// カード会社ごとの利用通知メールパーサートレイト。
pub trait CardEmailParser: Send + Sync {
    /// 対応するカード会社を返す。
    fn issuer(&self) -> CardIssuer;

    /// 送信元アドレスと件名から、この会社が扱う利用通知メールか判定する。
    fn supports(&self, from: &str, subject: &str) -> bool;

    /// 取り込み対象外として無視すべき件名(速報版など)か判定する。
    fn is_ignorable(&self, subject: &str) -> bool;

    /// Gmail API の検索クエリに組み込む送信元条件を返す。
    fn gmail_query_part(&self) -> &'static str;

    /// メール本文(平文)から利用明細を抽出する。1 通に複数の利用が載る場合は複数件返す。
    fn parse(&self, body: &str) -> Result<Vec<ParsedEmailUsage>>;
}

/// 楽天カード用メールパーサー。
pub struct RakutenEmailParser;

/// 三井住友カード(Vpass / Amazon Mastercard)用メールパーサー。
pub struct VpassEmailParser;

/// JCB 用メールパーサー。
pub struct JcbEmailParser;

/// ペイディ用メールパーサー。
pub struct PaidyEmailParser;

impl CardEmailParser for RakutenEmailParser {
    fn issuer(&self) -> CardIssuer {
        RAKUTEN_EMAIL_SPEC.issuer
    }

    fn supports(&self, from: &str, subject: &str) -> bool {
        supports_spec(&RAKUTEN_EMAIL_SPEC, from, subject)
    }

    fn is_ignorable(&self, subject: &str) -> bool {
        is_ignorable_spec(&RAKUTEN_EMAIL_SPEC, subject)
    }

    fn gmail_query_part(&self) -> &'static str {
        RAKUTEN_EMAIL_SPEC.gmail_query_part
    }

    fn parse(&self, body: &str) -> Result<Vec<ParsedEmailUsage>> {
        parse_usages_with_spec(&RAKUTEN_EMAIL_SPEC, body)
    }
}

impl CardEmailParser for VpassEmailParser {
    fn issuer(&self) -> CardIssuer {
        VPASS_EMAIL_SPEC.issuer
    }

    fn supports(&self, from: &str, subject: &str) -> bool {
        supports_spec(&VPASS_EMAIL_SPEC, from, subject)
    }

    fn is_ignorable(&self, subject: &str) -> bool {
        is_ignorable_spec(&VPASS_EMAIL_SPEC, subject)
    }

    fn gmail_query_part(&self) -> &'static str {
        VPASS_EMAIL_SPEC.gmail_query_part
    }

    fn parse(&self, body: &str) -> Result<Vec<ParsedEmailUsage>> {
        parse_usages_with_spec(&VPASS_EMAIL_SPEC, body)
    }
}

impl CardEmailParser for JcbEmailParser {
    fn issuer(&self) -> CardIssuer {
        JCB_EMAIL_SPEC.issuer
    }

    fn supports(&self, from: &str, subject: &str) -> bool {
        supports_spec(&JCB_EMAIL_SPEC, from, subject)
    }

    fn is_ignorable(&self, subject: &str) -> bool {
        is_ignorable_spec(&JCB_EMAIL_SPEC, subject)
    }

    fn gmail_query_part(&self) -> &'static str {
        JCB_EMAIL_SPEC.gmail_query_part
    }

    fn parse(&self, body: &str) -> Result<Vec<ParsedEmailUsage>> {
        parse_usages_with_spec(&JCB_EMAIL_SPEC, body)
    }
}

impl CardEmailParser for PaidyEmailParser {
    fn issuer(&self) -> CardIssuer {
        PAIDY_EMAIL_SPEC.issuer
    }

    fn supports(&self, from: &str, subject: &str) -> bool {
        supports_spec(&PAIDY_EMAIL_SPEC, from, subject)
    }

    fn is_ignorable(&self, subject: &str) -> bool {
        is_ignorable_spec(&PAIDY_EMAIL_SPEC, subject)
    }

    fn gmail_query_part(&self) -> &'static str {
        PAIDY_EMAIL_SPEC.gmail_query_part
    }

    fn parse(&self, body: &str) -> Result<Vec<ParsedEmailUsage>> {
        parse_usages_with_spec(&PAIDY_EMAIL_SPEC, body)
    }
}

/// 登録済みの全カード会社メールパーサーを返す。
pub fn all_email_parsers() -> Vec<Box<dyn CardEmailParser>> {
    vec![
        Box::new(RakutenEmailParser),
        Box::new(VpassEmailParser),
        Box::new(JcbEmailParser),
        Box::new(PaidyEmailParser),
    ]
}

/// 会社ごとの送信元条件をまとめて Gmail 検索クエリを組み立てる。
pub fn build_gmail_search_query(
    parsers: &[Box<dyn CardEmailParser>],
    after_date: NaiveDate,
) -> String {
    let parts: Vec<&str> = parsers
        .iter()
        .map(|p| p.gmail_query_part())
        .filter(|s| !s.trim().is_empty())
        .collect();
    let after_str = after_date.format("%Y/%m/%d");
    if parts.is_empty() {
        format!("after:{after_str}")
    } else {
        format!("({}) after:{after_str}", parts.join(" OR "))
    }
}

/// `From` ヘッダーから実際のメールアドレスを取り出す(表示名によるなりすましを防ぐ)。
pub fn extract_email_address(from_header: &str) -> String {
    let trimmed = from_header.trim();
    if let Some(start) = trimmed.rfind('<') {
        if let Some(end_offset) = trimmed[start + 1..].find('>') {
            return trimmed[start + 1..start + 1 + end_offset]
                .trim()
                .to_ascii_lowercase();
        }
    }
    trimmed
        .trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>')
        .trim()
        .to_ascii_lowercase()
}

/// `From` ヘッダーから送信元ドメインを取り出す。
pub fn extract_sender_domain(from_header: &str) -> Option<String> {
    let address = extract_email_address(from_header);
    let (_, domain) = address.rsplit_once('@')?;
    let clean = domain.trim().trim_end_matches('.');
    if clean.is_empty() || clean.contains(char::is_whitespace) {
        return None;
    }
    Some(clean.to_string())
}

fn domain_matches(domain: &str, allowed: &str) -> bool {
    let allowed_lower = allowed.to_ascii_lowercase();
    domain == allowed_lower || domain.ends_with(&format!(".{allowed_lower}"))
}

fn supports_spec(spec: &EmailParserSpec, from: &str, subject: &str) -> bool {
    let Some(domain) = extract_sender_domain(from) else {
        return false;
    };
    let domain_ok = spec
        .sender_domains
        .iter()
        .any(|allowed| domain_matches(&domain, allowed));
    if !domain_ok {
        return false;
    }

    let normalized_subject: String = subject.nfkc().collect();
    spec.subject_keywords.iter().any(|kw| {
        let normalized_kw: String = kw.nfkc().collect();
        normalized_subject.contains(&normalized_kw)
    })
}

fn is_ignorable_spec(spec: &EmailParserSpec, subject: &str) -> bool {
    let normalized_subject: String = subject.nfkc().collect();
    spec.ignorable_subject_keywords.iter().any(|kw| {
        let normalized_kw: String = kw.nfkc().collect();
        normalized_subject.contains(&normalized_kw)
    })
}

/// 本文に指定のカード下 4 桁が含まれているか判定する。
///
/// 「下4桁」「末尾」「カード番号」「****」「××××」「XXXX」などの直後に
/// 該当の 4 桁数字が現れる場合のみ一致とみなす(金額や西暦との誤一致を避ける)。
pub fn body_contains_card_last4(body: &str, last4: &str) -> bool {
    let trimmed = last4.trim();
    if trimmed.len() != 4 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let normalized: String = body.nfkc().collect();
    let pattern = format!(
        r"(?i)(?:下4桁|末尾|カード番号|\*{{2,}}|×{{2,}}|x{{2,}})[^0-9\r\n]{{0,12}}(?:[^0-9]|^){}(?:[^0-9]|$)",
        regex::escape(trimmed)
    );
    match Regex::new(&pattern) {
        Ok(re) => re.is_match(&normalized),
        Err(_) => false,
    }
}

/// Gmail API の `users.messages.get?format=full` 応答からヘッダーと平文本文を取り出す。
///
/// 本文は `text/plain` を優先し、なければ `text/html` からタグを除いた文字列を使う。
pub fn extract_email_from_gmail_message(msg: &GmailMessage) -> Result<ExtractedEmail> {
    if msg.id.trim().is_empty() {
        return Err(KakeiboError::Validation(
            "Gmail のメッセージIDが空です。".to_string(),
        ));
    }

    let Some(payload) = msg.payload.as_ref() else {
        return Err(KakeiboError::Validation(
            "メールの本文情報が見つかりませんでした。".to_string(),
        ));
    };

    let from_raw = find_header(payload, "From").unwrap_or_default();
    let from_address = extract_email_address(&from_raw);
    let subject = find_header(payload, "Subject")
        .unwrap_or_default()
        .trim()
        .to_string();

    let received_at = parse_gmail_received_at(msg.internal_date.as_deref(), payload);

    let plain = find_mime_part_text(payload, "text/plain")?;
    let body = match plain {
        Some(text) if !text.trim().is_empty() => text,
        _ => match find_mime_part_text(payload, "text/html")? {
            Some(html) => html_to_text(&html)?,
            None => String::new(),
        },
    };

    Ok(ExtractedEmail {
        gmail_message_id: msg.id.clone(),
        from_address: if from_address.is_empty() {
            from_raw.trim().to_string()
        } else {
            from_address
        },
        subject,
        received_at,
        body,
    })
}

fn parse_gmail_received_at(
    internal_date: Option<&str>,
    payload: &GmailMessagePart,
) -> DateTime<FixedOffset> {
    if let Some(raw_ms) = internal_date {
        if let Ok(ms) = raw_ms.trim().parse::<i64>() {
            if let Some(utc_dt) = DateTime::from_timestamp_millis(ms) {
                return utc_dt.with_timezone(&jst_offset());
            }
        }
    }
    if let Some(date_header) = find_header(payload, "Date") {
        if let Ok(parsed) = DateTime::parse_from_rfc2822(date_header.trim()) {
            return parsed.with_timezone(&jst_offset());
        }
    }
    now_jst()
}

fn find_header(part: &GmailMessagePart, name: &str) -> Option<String> {
    let headers = part.headers.as_ref()?;
    headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.clone())
}

fn find_mime_part_text(part: &GmailMessagePart, target_mime: &str) -> Result<Option<String>> {
    if let Some(mime) = part.mime_type.as_deref() {
        let base_mime = mime.split(';').next().unwrap_or("").trim();
        if base_mime.eq_ignore_ascii_case(target_mime) {
            if let Some(data) = part.body.as_ref().and_then(|b| b.data.as_deref()) {
                let bytes = decode_gmail_base64url(data)?;
                let charset = find_header(part, "Content-Type").and_then(|ct| extract_charset(&ct));
                let decoded = decode_email_bytes(&bytes, charset.as_deref());
                return Ok(Some(decoded));
            }
        }
    }

    if let Some(children) = part.parts.as_ref() {
        for child in children {
            if let Some(found) = find_mime_part_text(child, target_mime)? {
                if !found.trim().is_empty() {
                    return Ok(Some(found));
                }
            }
        }
    }

    Ok(None)
}

/// Gmail API の base64url 文字列をバイト列にデコードする。
pub fn decode_gmail_base64url(data: &str) -> Result<Vec<u8>> {
    let compact: String = data
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '=')
        .collect();
    URL_SAFE_NO_PAD
        .decode(compact.as_bytes())
        .map_err(|_| KakeiboError::Validation("メール本文のデコードに失敗しました。".to_string()))
}

fn extract_charset(content_type: &str) -> Option<String> {
    for segment in content_type.split(';').skip(1) {
        let trimmed = segment.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("charset=") {
            let value = rest.trim().trim_matches(|c| c == '"' || c == '\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// バイト列を文字コード指定(なければ UTF-8 / ISO-2022-JP / Shift_JIS 推定)で文字列化する。
pub fn decode_email_bytes(bytes: &[u8], charset: Option<&str>) -> String {
    if let Some(label) = charset {
        if let Some(enc) = Encoding::for_label(label.as_bytes()) {
            let (cow, _, _) = enc.decode(bytes);
            return cow.into_owned();
        }
    }

    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }

    // ISO-2022-JP のエスケープシーケンス(ESC $)が含まれていれば ISO-2022-JP として解釈する
    if bytes.windows(2).any(|w| w == [0x1B, 0x24]) {
        let (cow, _, _) = encoding_rs::ISO_2022_JP.decode(bytes);
        return cow.into_owned();
    }

    let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    if !had_errors {
        return cow.into_owned();
    }

    String::from_utf8_lossy(bytes).into_owned()
}

/// HTML メール本文からタグを除き、改行を保った平文へ変換する。
pub fn html_to_text(html: &str) -> Result<String> {
    let style_re = Regex::new(r"(?is)<style\b[^>]*>.*?</style>")
        .map_err(|_| KakeiboError::DataIntegrity("正規表現の構築に失敗しました。".to_string()))?;
    let script_re = Regex::new(r"(?is)<script\b[^>]*>.*?</script>")
        .map_err(|_| KakeiboError::DataIntegrity("正規表現の構築に失敗しました。".to_string()))?;
    let block_break_re = Regex::new(r"(?i)<br\s*/?>|</(?:p|div|tr|li|h[1-6]|table|section)>")
        .map_err(|_| KakeiboError::DataIntegrity("正規表現の構築に失敗しました。".to_string()))?;
    let cell_sep_re = Regex::new(r"(?i)</(?:th|td)>")
        .map_err(|_| KakeiboError::DataIntegrity("正規表現の構築に失敗しました。".to_string()))?;
    let tag_re = Regex::new(r"(?s)<[^>]+>")
        .map_err(|_| KakeiboError::DataIntegrity("正規表現の構築に失敗しました。".to_string()))?;

    let no_style = style_re.replace_all(html, "");
    let no_script = script_re.replace_all(&no_style, "");
    let with_breaks = block_break_re.replace_all(&no_script, "\n");
    let with_cell_sep = cell_sep_re.replace_all(&with_breaks, " ");
    let stripped = tag_re.replace_all(&with_cell_sep, "");
    let unescaped = decode_html_entities(&stripped);

    let normalized_lines: Vec<String> = unescaped
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(|line| {
            line.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .collect();

    Ok(normalized_lines.join("\n"))
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';') {
            if semi_idx > 0 && semi_idx <= 12 {
                let entity = &after_amp[..semi_idx];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(&decoded);
                    rest = &after_amp[semi_idx + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "nbsp" => Some(" ".to_string()),
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "yen" => Some("¥".to_string()),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            let code = u32::from_str_radix(&entity[2..], 16).ok()?;
            char::from_u32(code).map(|c| c.to_string())
        }
        _ if entity.starts_with('#') => {
            let code = entity[1..].parse::<u32>().ok()?;
            char::from_u32(code).map(|c| c.to_string())
        }
        _ => None,
    }
}

/// ラベル候補を正規表現の選択子(NFKC 済み・エスケープ済み)にまとめる。
fn build_label_alternation(labels: &[&str]) -> String {
    labels
        .iter()
        .map(|label| {
            let normalized: String = label.nfkc().collect();
            regex::escape(&normalized)
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// 項目名の直前に許容する境界パターン(行頭・空白・記号・括弧)。
const LABEL_PREFIX: &str = r"(?:^|[\s■●◆・※【\[])";
/// 項目名と値の区切りパターン(:、空白、改行、】のいずれか)。
const FIELD_SEP: &str = r"(?:】\s*:?\s*|[ \t]*:[ \t]*(?:\n[ \t]*)?|[ \t]+|\n[ \t]*)";

#[derive(Debug)]
struct MatchedDate {
    start: usize,
    used_on: NaiveDate,
    used_at: Option<DateTime<FixedOffset>>,
}

/// 仕様定数(`EmailParserSpec`)に基づいて本文から利用明細一覧を解析する。
fn parse_usages_with_spec(spec: &EmailParserSpec, body: &str) -> Result<Vec<ParsedEmailUsage>> {
    let normalized_body: String = body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .nfkc()
        .collect();

    let date_alt = build_label_alternation(spec.date_labels);
    let date_pattern = format!(
        r"(?m){LABEL_PREFIX}(?:{date_alt}){FIELD_SEP}(?:(?P<y1>\d{{4}})[/\-\.](?P<m1>\d{{1,2}})[/\-\.](?P<d1>\d{{1,2}})|(?P<y2>\d{{4}})年[ \t]*(?P<m2>\d{{1,2}})月[ \t]*(?P<d2>\d{{1,2}})日)(?:[ \t]*\([^)\n]{{1,3}}\))?(?:[ \t]+(?:(?P<h1>\d{{1,2}}):(?P<min1>\d{{2}})(?::(?P<s1>\d{{2}}))?|(?P<h2>\d{{1,2}})時(?P<min2>\d{{1,2}})分(?:(?P<s2>\d{{1,2}})秒)?))?"
    );
    let date_re = Regex::new(&date_pattern)
        .map_err(|_| KakeiboError::DataIntegrity("日付パターンの構築に失敗しました。".into()))?;

    let mut matched_dates = Vec::new();
    for caps in date_re.captures_iter(&normalized_body) {
        let Some(whole) = caps.get(0) else {
            continue;
        };
        let (y_str, m_str, d_str) = match (caps.name("y1"), caps.name("m1"), caps.name("d1")) {
            (Some(y), Some(m), Some(d)) => (y.as_str(), m.as_str(), d.as_str()),
            _ => match (caps.name("y2"), caps.name("m2"), caps.name("d2")) {
                (Some(y), Some(m), Some(d)) => (y.as_str(), m.as_str(), d.as_str()),
                _ => continue,
            },
        };

        let year = y_str
            .parse::<i32>()
            .map_err(|_| KakeiboError::Validation("本文の利用日を解釈できませんでした。".into()))?;
        let month = m_str
            .parse::<u32>()
            .map_err(|_| KakeiboError::Validation("本文の利用日を解釈できませんでした。".into()))?;
        let day = d_str
            .parse::<u32>()
            .map_err(|_| KakeiboError::Validation("本文の利用日を解釈できませんでした。".into()))?;
        let used_on = NaiveDate::from_ymd_opt(year, month, day)
            .ok_or_else(|| KakeiboError::Validation("本文の利用日が無効な日付です。".into()))?;

        let time_tuple = match (caps.name("h1"), caps.name("min1")) {
            (Some(h), Some(m)) => {
                Some((h.as_str(), m.as_str(), caps.name("s1").map(|s| s.as_str())))
            }
            _ => match (caps.name("h2"), caps.name("min2")) {
                (Some(h), Some(m)) => {
                    Some((h.as_str(), m.as_str(), caps.name("s2").map(|s| s.as_str())))
                }
                _ => None,
            },
        };

        let used_at = match time_tuple {
            Some((h_str, min_str, s_opt)) => {
                let hour = h_str.parse::<u32>().map_err(|_| {
                    KakeiboError::Validation("本文の利用時刻を解釈できませんでした。".into())
                })?;
                let minute = min_str.parse::<u32>().map_err(|_| {
                    KakeiboError::Validation("本文の利用時刻を解釈できませんでした。".into())
                })?;
                let second = match s_opt {
                    Some(s_str) => s_str.parse::<u32>().map_err(|_| {
                        KakeiboError::Validation("本文の利用時刻を解釈できませんでした。".into())
                    })?,
                    None => 0,
                };
                let time = NaiveTime::from_hms_opt(hour, minute, second)
                    .ok_or_else(|| KakeiboError::Validation("本文の利用時刻が無効です。".into()))?;
                let naive_dt = used_on.and_time(time);
                let dt = jst_offset()
                    .from_local_datetime(&naive_dt)
                    .single()
                    .ok_or_else(|| {
                        KakeiboError::Validation("本文の利用日時を解釈できませんでした。".into())
                    })?;
                Some(dt)
            }
            None => None,
        };

        matched_dates.push(MatchedDate {
            start: whole.start(),
            used_on,
            used_at,
        });
    }

    if matched_dates.is_empty() {
        return Err(KakeiboError::Validation(
            "本文から利用日を読み取れませんでした。".to_string(),
        ));
    }

    let shop_alt = build_label_alternation(spec.shop_labels);
    let shop_pattern = format!(r"(?m){LABEL_PREFIX}(?:{shop_alt}){FIELD_SEP}(?P<shop>[^\n]+)");
    let shop_re = Regex::new(&shop_pattern)
        .map_err(|_| KakeiboError::DataIntegrity("店名パターンの構築に失敗しました。".into()))?;

    let amount_alt = build_label_alternation(spec.amount_labels);
    let amount_pattern = format!(
        r"(?m){LABEL_PREFIX}(?:{amount_alt}){FIELD_SEP}(?:[¥￥]|JPY)?[ \t]*(?P<amount>[0-9][0-9,]*)[ \t]*円?"
    );
    let amount_re = Regex::new(&amount_pattern)
        .map_err(|_| KakeiboError::DataIntegrity("金額パターンの構築に失敗しました。".into()))?;

    let all_labels: Vec<String> = spec
        .date_labels
        .iter()
        .chain(spec.shop_labels.iter())
        .chain(spec.amount_labels.iter())
        .map(|s| s.nfkc().collect::<String>())
        .collect();

    let mut usages = Vec::with_capacity(matched_dates.len());
    for (idx, date_match) in matched_dates.iter().enumerate() {
        let end = matched_dates
            .get(idx + 1)
            .map_or(normalized_body.len(), |next| next.start);
        let block = &normalized_body[date_match.start..end];

        // 1 件だけのメールは利用先や金額が利用日より前に載る形式にも対応する
        let shop_raw = extract_shop_from_block(&shop_re, block, &all_labels).or_else(|| {
            if matched_dates.len() == 1 {
                extract_shop_from_block(&shop_re, &normalized_body, &all_labels)
            } else {
                None
            }
        });
        let Some(shop_name) = shop_raw else {
            return Err(KakeiboError::Validation(
                "本文から利用先を読み取れませんでした。".to_string(),
            ));
        };

        let amount_raw = extract_amount_from_block(&amount_re, block).or_else(|| {
            if matched_dates.len() == 1 {
                extract_amount_from_block(&amount_re, &normalized_body)
            } else {
                None
            }
        });
        let Some(amount) = amount_raw else {
            return Err(KakeiboError::Validation(
                "本文から利用金額を読み取れませんでした。".to_string(),
            ));
        };

        usages.push(ParsedEmailUsage {
            used_on: date_match.used_on,
            used_at: date_match.used_at,
            amount,
            shop_name,
        });
    }

    Ok(usages)
}

fn extract_shop_from_block(shop_re: &Regex, block: &str, all_labels: &[String]) -> Option<String> {
    for caps in shop_re.captures_iter(block) {
        let candidate = caps.name("shop")?.as_str().trim();
        if candidate.is_empty() {
            continue;
        }
        // 値が空で次の項目行を吸い込んでしまった場合は除外する
        let stripped = candidate.trim_start_matches(['■', '●', '◆', '・', '※', '【', '[']);
        let looks_like_label = all_labels.iter().any(|lbl| {
            if let Some(rest) = stripped.strip_prefix(lbl.as_str()) {
                rest.is_empty()
                    || rest.starts_with(':')
                    || rest.starts_with('】')
                    || rest.starts_with(' ')
                    || rest.starts_with('\t')
            } else {
                false
            }
        });
        if looks_like_label {
            continue;
        }
        let truncated: String = candidate.chars().take(MAX_SHOP_NAME_LEN).collect();
        return Some(truncated);
    }
    None
}

fn extract_amount_from_block(amount_re: &Regex, block: &str) -> Option<i64> {
    let caps = amount_re.captures(block)?;
    let digits = caps.name("amount")?.as_str().replace(',', "");
    let value = digits.parse::<i64>().ok()?;
    if !(MIN_EXPENSE_AMOUNT..=MAX_EXPENSE_AMOUNT).contains(&value) {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    fn ymd_hms(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> DateTime<FixedOffset> {
        let naive = ymd(y, m, d).and_hms_opt(h, min, s).expect("有効な日時");
        jst_offset()
            .from_local_datetime(&naive)
            .single()
            .expect("JST日時")
    }

    #[test]
    fn rakuten_parser_reads_single_and_multiple_usages_expected_format() {
        // ※想定の形式(実物未確認・すべて架空データ)
        let parser = RakutenEmailParser;
        assert!(parser.supports(
            "楽天カード株式会社 <info@mail.rakuten-card.co.jp>",
            "カード利用のお知らせ(本人ご利用分)"
        ));
        assert!(!parser.is_ignorable("カード利用のお知らせ(本人ご利用分)"));
        assert!(parser.is_ignorable("速報版 カード利用のお知らせ"));

        // なりすまし対策: 表示名にドメインが含まれていても実際のアドレスが別ドメインなら拒否
        assert!(!parser.supports(
            "\"info@mail.rakuten-card.co.jp\" <phishing@example.com>",
            "カード利用のお知らせ"
        ));

        // 複数利用が1通に載るケース(全角数字・全角コロン・時刻つき混在)
        let body = "\
いつも楽天カードをご利用いただきありがとうございます。

■利用日：２０２６／１２／１０ １４：３５
■利用先：サンプルスーパーマーケット
■利用金額：３，４８０円

■利用日: 2026年12月11日
■利用先: テストカフェ渋谷店
■利用金額: 580円
";
        let usages = parser.parse(body).expect("楽天想定メールを解析できること");
        assert_eq!(usages.len(), 2);
        assert_eq!(usages[0].used_on, ymd(2026, 12, 10));
        assert_eq!(usages[0].used_at, Some(ymd_hms(2026, 12, 10, 14, 35, 0)));
        assert_eq!(usages[0].shop_name, "サンプルスーパーマーケット");
        assert_eq!(usages[0].amount, 3_480);

        assert_eq!(usages[1].used_on, ymd(2026, 12, 11));
        assert_eq!(usages[1].used_at, None);
        assert_eq!(usages[1].shop_name, "テストカフェ渋谷店");
        assert_eq!(usages[1].amount, 580);
    }

    #[test]
    fn vpass_parser_reads_expected_format_with_space_and_newline_separators() {
        // ※想定の形式(実物未確認・すべて架空データ)
        let parser = VpassEmailParser;
        assert!(parser.supports(
            "三井住友カード <statement@contact.vpass.ne.jp>",
            "ご利用のお知らせ【三井住友カード】"
        ));
        assert!(parser.supports("notify@vpass.ne.jp", "ご利用のお知らせ"));

        // 項目名 + 改行 + 値 や 空白区切りのケース
        let body = "\
Amazon Mastercard ご利用のお知らせ
カード番号：****-****-****-5678

ご利用日時
2026/12/15 09:20
ご利用先　AMAZON.CO.JP
ご利用金額：4,980円
";
        let usages = parser.parse(body).expect("Vpass想定メールを解析できること");
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].used_on, ymd(2026, 12, 15));
        assert_eq!(usages[0].used_at, Some(ymd_hms(2026, 12, 15, 9, 20, 0)));
        assert_eq!(usages[0].shop_name, "AMAZON.CO.JP");
        assert_eq!(usages[0].amount, 4_980);
        assert!(body_contains_card_last4(body, "5678"));
        assert!(!body_contains_card_last4(body, "4980"));
    }

    #[test]
    fn jcb_parser_reads_expected_format_with_kanji_date_and_time() {
        // ※想定の形式(実物未確認・すべて架空データ)
        let parser = JcbEmailParser;
        assert!(parser.supports(
            "JCBカード <noreply@qa.jcb.co.jp>",
            "【JCB】カードご利用のお知らせ"
        ));

        let body = "\
【ご利用日時】2026年12月18日(金) 18時45分
【ご利用先】テスト書店オンライン
【ご利用金額】¥1,980円
";
        let usages = parser.parse(body).expect("JCB想定メールを解析できること");
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].used_on, ymd(2026, 12, 18));
        assert_eq!(usages[0].used_at, Some(ymd_hms(2026, 12, 18, 18, 45, 0)));
        assert_eq!(usages[0].shop_name, "テスト書店オンライン");
        assert_eq!(usages[0].amount, 1_980);
    }

    #[test]
    fn paidy_parser_reads_expected_format_even_when_shop_precedes_date() {
        // ※想定の形式(実物未確認・すべて架空データ)
        let parser = PaidyEmailParser;
        assert!(parser.supports("Paidy <no-reply@paidy.com>", "ペイディのご利用確認"));
        assert!(parser.supports("info@mail.paidy.com", "お支払いのお知らせ"));

        let body = "\
ペイディをご利用いただきありがとうございます。

ご利用店舗: 架空ファッションストア
ご利用日: 2026/12/19
ご利用金額: 12,800円
";
        let usages = parser
            .parse(body)
            .expect("ペイディ想定メールを解析できること");
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].used_on, ymd(2026, 12, 19));
        assert_eq!(usages[0].used_at, None);
        assert_eq!(usages[0].shop_name, "架空ファッションストア");
        assert_eq!(usages[0].amount, 12_800);
    }

    #[test]
    fn fails_entire_email_if_any_item_in_multi_usage_email_is_incomplete() {
        let parser = RakutenEmailParser;
        let broken = "\
利用日: 2026/12/10
利用先: サンプル店A
利用金額: 1,000円

利用日: 2026/12/11
利用先: サンプル店B
";
        let err = parser
            .parse(broken)
            .expect_err("欠損がある複数利用メールはエラー");
        // エラーメッセージに本文・店名・金額を含めないこと
        let msg = err.user_message();
        assert!(!msg.contains("サンプル店"));
        assert!(!msg.contains("1,000"));
    }

    #[test]
    fn extracts_text_plain_preferentially_and_falls_back_to_html_with_charset() {
        // text/plain (ISO-2022-JP) を優先して取り出す
        let plain_text = "利用日: 2026/12/20\n利用先: テスト薬局\n利用金額: 980円\n";
        let (iso_bytes, _, _) = encoding_rs::ISO_2022_JP.encode(plain_text);
        let plain_b64 = URL_SAFE_NO_PAD.encode(iso_bytes.as_ref());

        let msg_json = serde_json::json!({
            "id": "msg-iso-1",
            "internalDate": "1797724800000",
            "payload": {
                "mimeType": "multipart/alternative",
                "headers": [
                    { "name": "From", "value": "楽天カード <info@mail.rakuten-card.co.jp>" },
                    { "name": "Subject", "value": "カード利用のお知らせ" }
                ],
                "parts": [
                    {
                        "mimeType": "text/html",
                        "headers": [{ "name": "Content-Type", "value": "text/html; charset=UTF-8" }],
                        "body": { "data": URL_SAFE_NO_PAD.encode("<p>HTML版</p>") }
                    },
                    {
                        "mimeType": "text/plain",
                        "headers": [{ "name": "Content-Type", "value": "text/plain; charset=ISO-2022-JP" }],
                        "body": { "data": plain_b64 }
                    }
                ]
            }
        });
        let msg: GmailMessage = serde_json::from_value(msg_json).expect("JSONデシリアライズ");
        let extracted = extract_email_from_gmail_message(&msg).expect("本文取り出し");
        assert_eq!(extracted.gmail_message_id, "msg-iso-1");
        assert_eq!(extracted.from_address, "info@mail.rakuten-card.co.jp");
        assert_eq!(extracted.subject, "カード利用のお知らせ");
        assert!(extracted.body.contains("テスト薬局"));

        // text/plain がない場合は text/html からタグ・style・scriptを除いて抽出する
        let html_body = "\
<html><head><style>.x{color:red;}</style><script>alert(1)</script></head>\
<body><table>\
<tr><th>ご利用日時</th><td>2026/12/21 10:15</td></tr>\
<tr><th>ご利用先</th><td>テスト&amp;サンプル商店</td></tr>\
<tr><th>ご利用金額</th><td>2,300&nbsp;円</td></tr>\
</table></body></html>";
        let html_msg_json = serde_json::json!({
            "id": "msg-html-1",
            "internalDate": "1797811200000",
            "payload": {
                "mimeType": "text/html",
                "headers": [
                    { "name": "From", "value": "notify@contact.vpass.ne.jp" },
                    { "name": "Subject", "value": "ご利用のお知らせ" }
                ],
                "body": {
                    "data": URL_SAFE_NO_PAD.encode(html_body.as_bytes())
                }
            }
        });
        let html_msg: GmailMessage =
            serde_json::from_value(html_msg_json).expect("HTML JSONデシリアライズ");
        let extracted_html = extract_email_from_gmail_message(&html_msg).expect("HTML取り出し");
        let parsed = VpassEmailParser
            .parse(&extracted_html.body)
            .expect("HTML変換後の本文を解析できること");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].used_on, ymd(2026, 12, 21));
        assert_eq!(parsed[0].used_at, Some(ymd_hms(2026, 12, 21, 10, 15, 0)));
        assert_eq!(parsed[0].shop_name, "テスト&サンプル商店");
        assert_eq!(parsed[0].amount, 2_300);
    }

    #[test]
    fn builds_combined_gmail_search_query() {
        let parsers = all_email_parsers();
        let query = build_gmail_search_query(&parsers, ymd(2026, 11, 22));
        assert!(query.contains("from:mail.rakuten-card.co.jp"));
        assert!(query.contains("from:contact.vpass.ne.jp"));
        assert!(query.contains("from:qa.jcb.co.jp"));
        assert!(query.contains("from:paidy.com"));
        assert!(query.ends_with(" after:2026/11/22"));
    }
}
