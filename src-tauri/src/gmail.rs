//! Gmail 連携(OAuth 2.0 PKCE + ループバック、Keychain 保管、Gmail API、定期取り込み)。
//!
//! 安全の決まり:
//! - 要求する権限は読み取り専用(`https://www.googleapis.com/auth/gmail.readonly`)のみ。
//! - ブラウザ起動は Rust 側で行い、`https://accounts.google.com/` で始まる URL に限る。
//! - クライアントシークレット・アクセストークン・リフレッシュトークンは macOS キーチェーンにのみ保存する。
//! - ループバック待ち受けは 5 分で打ち切り、コールバックを 1 回受け取ったら閉じる。
//! - ログやエラーメッセージにメール本文・金額・店名・トークンを含めない。

use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, FixedOffset, Utc};
use kakeibo_core::email_import::{
    compute_gmail_after_date, get_email_sync_state, get_gmail_client_id, ingest_extracted_email,
    is_email_already_processed, record_email_sync_error, record_email_sync_success,
    set_gmail_client_id, EmailMessageStatus, EmailSyncState, EmailSyncSummary,
};
use kakeibo_core::email_parse::{
    all_email_parsers, build_gmail_search_query, extract_email_from_gmail_message, GmailMessage,
};
use kakeibo_core::time::format_datetime;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use url::Url;

/// Gmail の読み取り専用スコープ。
pub const GMAIL_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// Google OAuth 認可エンドポイント。
pub const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Google OAuth トークンエンドポイント。
pub const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
/// Google OAuth トークン失効エンドポイント。
pub const GOOGLE_REVOKE_ENDPOINT: &str = "https://oauth2.googleapis.com/revoke";
/// Gmail API のベース URL。
pub const GMAIL_API_BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";

/// ループバック待ち受けのタイムアウト(5 分)。
pub const OAUTH_CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
/// 定期取り込みの間隔(30 分)。
pub const EMAIL_SYNC_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// メール取り込み完了時にフロントエンドへ送るイベント名。
pub const EMAIL_SYNCED_EVENT: &str = "email-synced";

const KEYRING_SERVICE: &str = "io.github.iput2024arakawa.kakeibo";
const KEY_CLIENT_SECRET: &str = "gmail_client_secret";
const KEY_REFRESH_TOKEN: &str = "gmail_refresh_token";
const KEY_ACCESS_TOKEN: &str = "gmail_access_token";

const MAX_LIST_PAGES: usize = 50;
const MAX_CALLBACK_REQUEST_BYTES: usize = 8192;
const MAX_IGNORED_LOOPBACK_REQUESTS: usize = 10;
const ACCESS_TOKEN_REFRESH_MARGIN_SECS: i64 = 60;

/// Gmail 連携の接続状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GmailConnectionState {
    Unconfigured,
    Disconnected,
    Connected,
}

/// 画面に返す Gmail 連携状態。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailStatus {
    pub state: GmailConnectionState,
    pub client_id: Option<String>,
    pub has_client_secret: bool,
    pub is_syncing: bool,
}

/// フロントエンドへ通知するメール同期完了イベントペイロード。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailSyncedPayload {
    pub imported_count: usize,
    pub ignored_count: usize,
    pub failed_count: usize,
    pub no_card_count: usize,
    pub transaction_count: usize,
    pub last_synced_at: Option<String>,
}

/// 秘密情報(クライアントシークレット・トークン)の保管抽象。
///
/// 本番では macOS キーチェーン(`KeyringSecretStore`)を使い、
/// 単体テストではメモリ実装に差し替える。
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// macOS キーチェーン(`keyring` クレート)による秘密情報ストア。
pub struct KeyringSecretStore;

impl SecretStore for KeyringSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "キーチェーンの初期化に失敗しました。".to_string())?;
        match entry.get_password() {
            Ok(val) => Ok(Some(val)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("キーチェーンからの読み込みに失敗しました。".to_string()),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "キーチェーンの初期化に失敗しました。".to_string())?;
        entry
            .set_password(value)
            .map_err(|_| "キーチェーンへの保存に失敗しました。".to_string())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "キーチェーンの初期化に失敗しました。".to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("キーチェーンからの削除に失敗しました。".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedAccessToken {
    access_token: String,
    expires_at_epoch: i64,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenErrorResponse {
    #[serde(default)]
    error: Option<String>,
}

/// Gmail API (`users.messages.list`) の応答 JSON。
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GmailListMessagesResponse {
    #[serde(default)]
    pub messages: Option<Vec<GmailMessageRef>>,
    #[serde(default)]
    pub next_page_token: Option<String>,
}

/// Gmail API (`users.messages.list`) の 1 件分の参照。
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct GmailMessageRef {
    pub id: String,
}

/// ループバックで受け取った HTTP リクエストの解析結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OAuthCallbackRequest {
    /// `/callback` で認可コードと `state` を受け取った。
    Authorized { code: String, state: String },
    /// `/callback` で Google 側からエラー(キャンセル等)が返った。
    Denied { error: String },
    /// `/callback` だが必須パラメータが不足している。
    InvalidParams,
    /// `/favicon.ico` など無関係なパス。
    OtherPath,
}

/// PKCE 用の高エントロピーなランダム文字列(base64url、パディングなし)を生成する。
pub fn generate_random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// PKCE の `code_verifier` から S256 の `code_challenge` を計算する。
pub fn compute_pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// OAuth の `state` を定数時間で検証する。
pub fn verify_oauth_state(expected: &str, actual: &str) -> bool {
    if expected.is_empty() || expected.len() != actual.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in expected.bytes().zip(actual.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Google OAuth 2.0 認可画面の URL を組み立てる(読み取り専用スコープ・PKCE S256)。
pub fn build_authorization_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> Result<String, String> {
    let mut url = Url::parse(GOOGLE_AUTH_ENDPOINT)
        .map_err(|_| "認可URLの組み立てに失敗しました。".to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id.trim())
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GMAIL_READONLY_SCOPE)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    let built = url.to_string();
    validate_google_auth_url(&built)?;
    Ok(built)
}

/// ブラウザで開く URL が `https://accounts.google.com/` で始まる正当な URL か検証する。
pub fn validate_google_auth_url(raw_url: &str) -> Result<(), String> {
    if !raw_url.starts_with("https://accounts.google.com/") {
        return Err("許可されていないURLのためブラウザを開けませんでした。".to_string());
    }
    let parsed = Url::parse(raw_url)
        .map_err(|_| "認可URLの形式が不正なためブラウザを開けませんでした。".to_string())?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("accounts.google.com") {
        return Err("許可されていないURLのためブラウザを開けませんでした。".to_string());
    }
    Ok(())
}

/// ループバック HTTP リクエストの先頭行(`GET /callback?... HTTP/1.1`)を解析する。
pub fn parse_oauth_callback_request_line(request_line: &str) -> OAuthCallbackRequest {
    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        return OAuthCallbackRequest::OtherPath;
    };
    let Some(target) = parts.next() else {
        return OAuthCallbackRequest::OtherPath;
    };
    if !method.eq_ignore_ascii_case("GET") {
        return OAuthCallbackRequest::OtherPath;
    }

    let Ok(parsed) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return OAuthCallbackRequest::OtherPath;
    };
    if parsed.path() != "/callback" {
        return OAuthCallbackRequest::OtherPath;
    }

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }

    if let Some(err) = error {
        return OAuthCallbackRequest::Denied { error: err };
    }

    match (code, state) {
        (Some(c), Some(s)) if !c.trim().is_empty() && !s.trim().is_empty() => {
            OAuthCallbackRequest::Authorized { code: c, state: s }
        }
        _ => OAuthCallbackRequest::InvalidParams,
    }
}

/// ループバック HTTP レスポンスを構築する。
fn build_loopback_html_response(status_line: &str, heading: &str, message: &str) -> Vec<u8> {
    let body = format!(
        "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\">\
         <title>{heading}</title></head>\
         <body style=\"font-family:-apple-system,sans-serif;max-width:520px;margin:48px auto;padding:0 16px;line-height:1.6;\">\
         <h1>{heading}</h1><p>{message}</p></body></html>"
    );
    format!(
        "HTTP/1.1 {status_line}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         Cache-Control: no-store\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes()
}

/// バインド済みの `127.0.0.1` リスナーで OAuth コールバックを 1 回だけ受け取り、`state` を検証して認可コードを返す。
///
/// 指定時間(`timeout`)で打ち切り、コールバックを 1 回受け取ったら即座にリスナーを閉じる。
pub async fn await_oauth_callback(
    listener: TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, String> {
    let result = tokio::time::timeout(timeout, async move {
        let mut ignored_count = 0usize;
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|_| "ローカル待ち受けの接続受付に失敗しました。".to_string())?;

            let mut buf = vec![0u8; MAX_CALLBACK_REQUEST_BYTES];
            let read_res = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf))
                .await
                .map_err(|_| "ブラウザからの応答読み取りがタイムアウトしました。".to_string())?;
            let n = read_res
                .map_err(|_| "ブラウザからの応答読み取りに失敗しました。".to_string())?;

            let request_text = String::from_utf8_lossy(&buf[..n]);
            let first_line = request_text.lines().next().unwrap_or("");

            match parse_oauth_callback_request_line(first_line) {
                OAuthCallbackRequest::OtherPath => {
                    let resp = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp).await;
                    let _ = stream.shutdown().await;
                    ignored_count += 1;
                    if ignored_count >= MAX_IGNORED_LOOPBACK_REQUESTS {
                        return Err(
                            "Google からの認証リダイレクトを受け取れませんでした。もう一度やり直してください。"
                                .to_string(),
                        );
                    }
                    continue;
                }
                OAuthCallbackRequest::Denied { .. } => {
                    let resp = build_loopback_html_response(
                        "200 OK",
                        "接続がキャンセルされました",
                        "Google への接続がキャンセルされました。このタブを閉じてアプリに戻ってください。",
                    );
                    let _ = stream.write_all(&resp).await;
                    let _ = stream.shutdown().await;
                    return Err("Google への接続がキャンセルされました。".to_string());
                }
                OAuthCallbackRequest::InvalidParams => {
                    let resp = build_loopback_html_response(
                        "400 Bad Request",
                        "接続に失敗しました",
                        "認証情報が正しく受け取れませんでした。このタブを閉じてアプリからやり直してください。",
                    );
                    let _ = stream.write_all(&resp).await;
                    let _ = stream.shutdown().await;
                    return Err("認証コードを受け取れませんでした。".to_string());
                }
                OAuthCallbackRequest::Authorized { code, state } => {
                    if !verify_oauth_state(expected_state, &state) {
                        let resp = build_loopback_html_response(
                            "400 Bad Request",
                            "検証エラー",
                            "認証の検証(state)に失敗しました。このタブを閉じてアプリからやり直してください。",
                        );
                        let _ = stream.write_all(&resp).await;
                        let _ = stream.shutdown().await;
                        return Err(
                            "認証の検証(state)に失敗しました。もう一度やり直してください。"
                                .to_string(),
                        );
                    }

                    let resp = build_loopback_html_response(
                        "200 OK",
                        "Google に接続しました",
                        "認証が完了しました。このタブを閉じて家計簿アプリに戻ってください。",
                    );
                    let _ = stream.write_all(&resp).await;
                    let _ = stream.shutdown().await;
                    return Ok(code);
                }
            }
        }
    })
    .await;

    match result {
        Ok(inner) => inner,
        Err(_) => Err(
            "ブラウザでの認証が 5 分以内に完了しなかったため中止しました。もう一度お試しください。"
                .to_string(),
        ),
    }
}

/// Gmail API の `users.messages.list` 応答 JSON をパースする(通信なしテスト用にも公開)。
pub fn parse_gmail_list_response(json_str: &str) -> Result<GmailListMessagesResponse, String> {
    serde_json::from_str::<GmailListMessagesResponse>(json_str)
        .map_err(|_| "Gmail のメッセージ一覧応答を解釈できませんでした。".to_string())
}

/// Gmail API の `users.messages.get?format=full` 応答 JSON をパースする(通信なしテスト用にも公開)。
pub fn parse_gmail_message_response(json_str: &str) -> Result<GmailMessage, String> {
    serde_json::from_str::<GmailMessage>(json_str)
        .map_err(|_| "Gmail のメッセージ応答を解釈できませんでした。".to_string())
}

/// Gmail OAuth・同期・排他制御を管理するマネージャー。
pub struct GmailManager {
    secrets: Arc<dyn SecretStore>,
    http: reqwest::Client,
    sync_lock: Mutex<()>,
    oauth_lock: Mutex<()>,
}

impl GmailManager {
    /// macOS キーチェーンと rustls HTTP クライアントでマネージャーを初期化する。
    pub fn new() -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "HTTP クライアントの初期化に失敗しました。".to_string())?;

        Ok(Self {
            secrets: Arc::new(KeyringSecretStore),
            http,
            sync_lock: Mutex::new(()),
            oauth_lock: Mutex::new(()),
        })
    }

    #[cfg(test)]
    fn with_secret_store(secrets: Arc<dyn SecretStore>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("テスト用HTTPクライアント");
        Self {
            secrets,
            http,
            sync_lock: Mutex::new(()),
            oauth_lock: Mutex::new(()),
        }
    }

    /// 現在の接続状態を返す。
    pub async fn status(&self, pool: &SqlitePool) -> Result<GmailStatus, String> {
        let client_id = get_gmail_client_id(pool)
            .await
            .map_err(|err| err.user_message())?;

        let is_syncing = self.sync_lock.try_lock().is_err();

        // クライアント ID が未設定でも、シークレットの有無はキーチェーンから確認する
        let has_client_secret = self.secrets.get(KEY_CLIENT_SECRET)?.is_some();
        let has_refresh_token = if client_id.is_some() && has_client_secret {
            self.secrets.get(KEY_REFRESH_TOKEN)?.is_some()
        } else {
            false
        };

        let state = if client_id.is_none() || !has_client_secret {
            GmailConnectionState::Unconfigured
        } else if has_refresh_token {
            GmailConnectionState::Connected
        } else {
            GmailConnectionState::Disconnected
        };

        Ok(GmailStatus {
            state,
            client_id,
            has_client_secret,
            is_syncing,
        })
    }

    /// バックグラウンド定期同期用: キーチェーンを不要に触らず接続済みか確認する。
    pub async fn is_connected_for_background(&self, pool: &SqlitePool) -> bool {
        let Ok(Some(_)) = get_gmail_client_id(pool).await else {
            return false;
        };
        matches!(self.secrets.get(KEY_CLIENT_SECRET), Ok(Some(_)))
            && matches!(self.secrets.get(KEY_REFRESH_TOKEN), Ok(Some(_)))
    }

    /// クライアント ID(`app_settings`)とクライアントシークレット(キーチェーン)を保存する。
    ///
    /// シークレットがすでに保存済みの場合、`client_secret` を空または `None` のままにすれば
    /// 既存のシークレットを維持してクライアント ID だけ更新できる。
    pub async fn save_credentials(
        &self,
        pool: &SqlitePool,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> Result<GmailStatus, String> {
        let trimmed_id = client_id.trim();
        if trimmed_id.is_empty() {
            return Err("クライアントIDを入力してください。".to_string());
        }

        let prev_client_id = get_gmail_client_id(pool)
            .await
            .map_err(|err| err.user_message())?;
        let has_existing_secret = self.secrets.get(KEY_CLIENT_SECRET)?.is_some();

        let new_secret = client_secret.map(str::trim).filter(|s| !s.is_empty());
        if new_secret.is_none() && !has_existing_secret {
            return Err("クライアントシークレットを入力してください。".to_string());
        }

        set_gmail_client_id(pool, trimmed_id)
            .await
            .map_err(|err| err.user_message())?;

        if let Some(secret) = new_secret {
            self.secrets.set(KEY_CLIENT_SECRET, secret)?;
        }

        // クライアント ID またはシークレットが変更された場合は古いトークンを消す
        let id_changed = prev_client_id.as_deref() != Some(trimmed_id);
        if id_changed || new_secret.is_some() {
            let _ = self.secrets.delete(KEY_REFRESH_TOKEN);
            let _ = self.secrets.delete(KEY_ACCESS_TOKEN);
        }

        self.status(pool).await
    }

    /// Google OAuth 2.0 (PKCE + ループバック) で接続し、トークンをキーチェーンに保存する。
    pub async fn connect(&self, app: &AppHandle, pool: &SqlitePool) -> Result<GmailStatus, String> {
        let _oauth_guard = self.oauth_lock.try_lock().map_err(|_| {
            "Google との接続処理を実行中です。ブラウザの画面を確認してください。".to_string()
        })?;

        let client_id = get_gmail_client_id(pool)
            .await
            .map_err(|err| err.user_message())?
            .ok_or_else(|| {
                "先にクライアントIDとクライアントシークレットを保存してください。".to_string()
            })?;
        let client_secret = self.secrets.get(KEY_CLIENT_SECRET)?.ok_or_else(|| {
            "先にクライアントIDとクライアントシークレットを保存してください。".to_string()
        })?;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| "認証受け取り用のローカルポートを開けませんでした。".to_string())?;
        let port = listener
            .local_addr()
            .map_err(|_| "認証受け取り用のポート番号を取得できませんでした。".to_string())?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let verifier = generate_random_token();
        let challenge = compute_pkce_challenge(&verifier);
        let state = generate_random_token();

        let auth_url = build_authorization_url(&client_id, &redirect_uri, &challenge, &state)?;
        validate_google_auth_url(&auth_url)?;

        // ブラウザ起動は Rust 側でのみ行う(画面側には URL を開く権限を与えない)
        app.opener()
            .open_url(&auth_url, None::<&str>)
            .map_err(|_| {
                "ブラウザを開けませんでした。既定のブラウザ設定を確認してください。".to_string()
            })?;

        let code = await_oauth_callback(listener, &state, OAUTH_CALLBACK_TIMEOUT).await?;

        let token_res = self
            .exchange_authorization_code(
                &client_id,
                &client_secret,
                &code,
                &verifier,
                &redirect_uri,
            )
            .await?;

        let refresh_token = token_res.refresh_token.ok_or_else(|| {
            "Google からリフレッシュトークンが返されませんでした。Google アカウントの連携を一度解除してから再接続してください。"
                .to_string()
        })?;

        self.secrets.set(KEY_REFRESH_TOKEN, &refresh_token)?;
        self.save_access_token(&token_res.access_token, token_res.expires_in)?;

        self.status(pool).await
    }

    /// Google との連携を切断し、キーチェーンのトークン削除と Google 側への失効依頼を行う。
    pub async fn disconnect(&self, pool: &SqlitePool) -> Result<GmailStatus, String> {
        let refresh_token = self.secrets.get(KEY_REFRESH_TOKEN).ok().flatten();
        let access_token = self
            .secrets
            .get(KEY_ACCESS_TOKEN)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<CachedAccessToken>(&raw).ok())
            .map(|c| c.access_token);

        // 先にキーチェーンからトークンを削除して確実にローカル切断する
        self.secrets.delete(KEY_REFRESH_TOKEN)?;
        self.secrets.delete(KEY_ACCESS_TOKEN)?;

        // Google のトークン失効エンドポイントにも失効を依頼する(オフライン等でも切断自体は完了させる)
        if let Some(token_to_revoke) = refresh_token.or(access_token) {
            let _ = self
                .http
                .post(GOOGLE_REVOKE_ENDPOINT)
                .timeout(Duration::from_secs(10))
                .form(&[("token", token_to_revoke.as_str())])
                .send()
                .await;
        }

        self.status(pool).await
    }

    /// Gmail から利用通知メールを取り込み、完了イベントを画面へ送る。
    ///
    /// 同時に 2 つ走らないように `sync_lock` で排他制御する。
    pub async fn sync_now(
        &self,
        app: &AppHandle,
        pool: &SqlitePool,
    ) -> Result<(EmailSyncSummary, EmailSyncState), String> {
        let _guard = self
            .sync_lock
            .try_lock()
            .map_err(|_| "メールの取り込みを実行中です。完了までお待ちください。".to_string())?;

        match self.run_sync_inner(pool).await {
            Ok((summary, state)) => {
                let _ = app.emit(
                    EMAIL_SYNCED_EVENT,
                    EmailSyncedPayload {
                        imported_count: summary.imported_count,
                        ignored_count: summary.ignored_count,
                        failed_count: summary.failed_count,
                        no_card_count: summary.no_card_count,
                        transaction_count: summary.transaction_count,
                        last_synced_at: state.last_synced_at.map(format_datetime),
                    },
                );
                crate::notifications::evaluate_and_notify_best_effort(app, pool).await;
                Ok((summary, state))
            }
            Err(err_msg) => {
                let _ = record_email_sync_error(pool, &err_msg).await;
                Err(err_msg)
            }
        }
    }

    /// 30 分ごとの定期同期用エントリポイント(未接続または既に実行中なら何もしない)。
    pub async fn sync_if_connected_background(&self, app: &AppHandle, pool: &SqlitePool) {
        if !self.is_connected_for_background(pool).await {
            return;
        }
        let Ok(_guard) = self.sync_lock.try_lock() else {
            return;
        };

        match self.run_sync_inner(pool).await {
            Ok((summary, state)) => {
                let _ = app.emit(
                    EMAIL_SYNCED_EVENT,
                    EmailSyncedPayload {
                        imported_count: summary.imported_count,
                        ignored_count: summary.ignored_count,
                        failed_count: summary.failed_count,
                        no_card_count: summary.no_card_count,
                        transaction_count: summary.transaction_count,
                        last_synced_at: state.last_synced_at.map(format_datetime),
                    },
                );
                crate::notifications::evaluate_and_notify_best_effort(app, pool).await;
            }
            Err(err_msg) => {
                let _ = record_email_sync_error(pool, &err_msg).await;
            }
        }
    }

    async fn run_sync_inner(
        &self,
        pool: &SqlitePool,
    ) -> Result<(EmailSyncSummary, EmailSyncState), String> {
        let access_token = self.get_valid_access_token(pool).await?;
        let state = get_email_sync_state(pool)
            .await
            .map_err(|err| err.user_message())?;
        let after_date = compute_gmail_after_date(&state);

        let parsers = all_email_parsers();
        let query = build_gmail_search_query(&parsers, after_date);

        let mut message_ids = self.list_message_ids(&access_token, &query).await?;
        // 古い順に処理する(email_tracking_since に最も古いメールの利用日が入るようにするため)
        message_ids.reverse();

        let mut summary = EmailSyncSummary::default();

        for msg_id in message_ids {
            if is_email_already_processed(pool, &msg_id)
                .await
                .map_err(|err| err.user_message())?
            {
                continue;
            }

            let gmail_msg = self.fetch_message(&access_token, &msg_id).await?;
            let extracted =
                extract_email_from_gmail_message(&gmail_msg).map_err(|err| err.user_message())?;
            let ingest = ingest_extracted_email(pool, &extracted)
                .await
                .map_err(|err| err.user_message())?;

            if ingest.already_processed {
                continue;
            }

            summary.checked_count += 1;
            match ingest.status {
                EmailMessageStatus::Imported => {
                    summary.imported_count += 1;
                    summary.transaction_count +=
                        ingest.created_count + ingest.matched_existing_csv_count;
                }
                EmailMessageStatus::Ignored => summary.ignored_count += 1,
                EmailMessageStatus::Failed => summary.failed_count += 1,
                EmailMessageStatus::NoCard => summary.no_card_count += 1,
            }
        }

        let updated_state = record_email_sync_success(pool, &summary)
            .await
            .map_err(|err| err.user_message())?;
        Ok((summary, updated_state))
    }

    fn save_access_token(&self, access_token: &str, expires_in: Option<i64>) -> Result<(), String> {
        let ttl = expires_in.unwrap_or(3600).max(60);
        let cached = CachedAccessToken {
            access_token: access_token.to_string(),
            expires_at_epoch: Utc::now().timestamp() + ttl,
        };
        let serialized = serde_json::to_string(&cached)
            .map_err(|_| "アクセストークンの保存形式変換に失敗しました。".to_string())?;
        self.secrets.set(KEY_ACCESS_TOKEN, &serialized)
    }

    async fn get_valid_access_token(&self, pool: &SqlitePool) -> Result<String, String> {
        if let Some(raw) = self.secrets.get(KEY_ACCESS_TOKEN)? {
            if let Ok(cached) = serde_json::from_str::<CachedAccessToken>(&raw) {
                if cached.expires_at_epoch
                    > Utc::now().timestamp() + ACCESS_TOKEN_REFRESH_MARGIN_SECS
                {
                    return Ok(cached.access_token);
                }
            }
        }

        let client_id = get_gmail_client_id(pool)
            .await
            .map_err(|err| err.user_message())?
            .ok_or_else(|| {
                "Gmail に接続していません。設定画面から接続してください。".to_string()
            })?;
        let client_secret = self.secrets.get(KEY_CLIENT_SECRET)?.ok_or_else(|| {
            "Gmail に接続していません。設定画面から接続してください。".to_string()
        })?;
        let refresh_token = self.secrets.get(KEY_REFRESH_TOKEN)?.ok_or_else(|| {
            "Gmail に接続していません。設定画面から接続してください。".to_string()
        })?;

        let response = self
            .http
            .post(GOOGLE_TOKEN_ENDPOINT)
            .form(&[
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
                ("refresh_token", refresh_token.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await
            .map_err(|_| "Google の認証サーバーに接続できませんでした。".to_string())?;

        if !response.status().is_success() {
            let status = response.status();
            let err_body = response.text().await.unwrap_or_default();
            if status.as_u16() == 400 {
                if let Ok(parsed) = serde_json::from_str::<GoogleTokenErrorResponse>(&err_body) {
                    if parsed.error.as_deref() == Some("invalid_grant") {
                        let _ = self.secrets.delete(KEY_REFRESH_TOKEN);
                        let _ = self.secrets.delete(KEY_ACCESS_TOKEN);
                        return Err(
                            "Gmail の認証期限が切れました。設定画面から接続し直してください。"
                                .to_string(),
                        );
                    }
                }
            }
            return Err("アクセストークンの更新に失敗しました。".to_string());
        }

        let token_res: GoogleTokenResponse = response
            .json()
            .await
            .map_err(|_| "トークン更新の応答を解釈できませんでした。".to_string())?;

        if let Some(new_refresh) = token_res.refresh_token.as_deref() {
            self.secrets.set(KEY_REFRESH_TOKEN, new_refresh)?;
        }
        self.save_access_token(&token_res.access_token, token_res.expires_in)?;
        Ok(token_res.access_token)
    }

    async fn exchange_authorization_code(
        &self,
        client_id: &str,
        client_secret: &str,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<GoogleTokenResponse, String> {
        let response = self
            .http
            .post(GOOGLE_TOKEN_ENDPOINT)
            .form(&[
                ("client_id", client_id),
                ("client_secret", client_secret),
                ("code", code),
                ("code_verifier", code_verifier),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|_| "Google の認証サーバーに接続できませんでした。".to_string())?;

        if !response.status().is_success() {
            return Err(
                "Google との認証トークン交換に失敗しました。クライアントIDとシークレットを確認してください。"
                    .to_string(),
            );
        }

        response
            .json::<GoogleTokenResponse>()
            .await
            .map_err(|_| "認証トークン応答の解析に失敗しました。".to_string())
    }

    async fn list_message_ids(
        &self,
        access_token: &str,
        query: &str,
    ) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        let mut page_token: Option<String> = None;

        for _ in 0..MAX_LIST_PAGES {
            let mut url = Url::parse(&format!("{GMAIL_API_BASE}/messages"))
                .map_err(|_| "Gmail API の URL 構築に失敗しました。".to_string())?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("q", query);
                pairs.append_pair("maxResults", "100");
                if let Some(ref pt) = page_token {
                    pairs.append_pair("pageToken", pt);
                }
            }

            let response = self
                .http
                .get(url)
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| "Gmail からのメール一覧取得に失敗しました。".to_string())?;

            if response.status().as_u16() == 401 {
                return Err(
                    "Gmail の認証が無効です。設定画面から接続し直してください。".to_string()
                );
            }
            if !response.status().is_success() {
                return Err("Gmail API の呼び出しに失敗しました。".to_string());
            }

            let body_text = response
                .text()
                .await
                .map_err(|_| "Gmail API 応答の読み取りに失敗しました。".to_string())?;
            let parsed = parse_gmail_list_response(&body_text)?;

            if let Some(messages) = parsed.messages {
                for m in messages {
                    ids.push(m.id);
                }
            }

            match parsed.next_page_token {
                Some(next) if !next.trim().is_empty() => page_token = Some(next),
                _ => break,
            }
        }

        Ok(ids)
    }

    async fn fetch_message(
        &self,
        access_token: &str,
        message_id: &str,
    ) -> Result<GmailMessage, String> {
        let mut url = Url::parse(&format!("{GMAIL_API_BASE}/messages/{message_id}"))
            .map_err(|_| "Gmail API のメッセージ URL 構築に失敗しました。".to_string())?;
        url.query_pairs_mut().append_pair("format", "full");

        let response = self
            .http
            .get(url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|_| "Gmail からのメール本文取得に失敗しました。".to_string())?;

        if !response.status().is_success() {
            return Err("Gmail からメールを取得できませんでした。".to_string());
        }

        let body_text = response
            .text()
            .await
            .map_err(|_| "Gmail 応答の読み取りに失敗しました。".to_string())?;
        parse_gmail_message_response(&body_text)
    }
}

/// アプリ起動中 30 分ごとに Gmail 取り込みを実行するバックグラウンドタスクを起動する。
pub fn spawn_periodic_email_sync(app: AppHandle, pool: SqlitePool, gmail: Arc<GmailManager>) {
    tauri::async_runtime::spawn(async move {
        let start = tokio::time::Instant::now() + EMAIL_SYNC_INTERVAL;
        let mut interval = tokio::time::interval_at(start, EMAIL_SYNC_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            gmail.sync_if_connected_background(&app, &pool).await;
        }
    });
}

#[allow(dead_code)]
fn _assert_datetime_type(_dt: DateTime<FixedOffset>) {}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;

    use super::*;
    use kakeibo_core::db::open_in_memory;
    use kakeibo_core::email_parse::CardEmailParser;
    use kakeibo_core::email_parse::RakutenEmailParser;
    use tokio::net::TcpStream;

    struct InMemorySecretStore {
        map: StdMutex<HashMap<String, String>>,
    }

    impl InMemorySecretStore {
        fn new() -> Self {
            Self {
                map: StdMutex::new(HashMap::new()),
            }
        }
    }

    impl SecretStore for InMemorySecretStore {
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.map.lock().expect("lock").get(key).cloned())
        }

        fn set(&self, key: &str, value: &str) -> Result<(), String> {
            self.map
                .lock()
                .expect("lock")
                .insert(key.to_string(), value.to_string());
            Ok(())
        }

        fn delete(&self, key: &str) -> Result<(), String> {
            self.map.lock().expect("lock").remove(key);
            Ok(())
        }
    }

    #[test]
    fn builds_valid_oauth_url_with_readonly_scope_and_pkce() {
        // RFC 7636 Appendix B テストベクタで S256 計算を検証
        let rfc_verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            compute_pkce_challenge(rfc_verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );

        let challenge = compute_pkce_challenge(rfc_verifier);
        let url_str = build_authorization_url(
            "test-client-id.apps.googleusercontent.com",
            "http://127.0.0.1:54321/callback",
            &challenge,
            "state-abc-123",
        )
        .expect("認可URLを組み立てられること");

        assert!(url_str.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        let parsed = Url::parse(&url_str).expect("有効なURL");
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

        assert_eq!(
            params.get("client_id").map(String::as_str),
            Some("test-client-id.apps.googleusercontent.com")
        );
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:54321/callback")
        );
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some("https://www.googleapis.com/auth/gmail.readonly")
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            params.get("code_challenge").map(String::as_str),
            Some(challenge.as_str())
        );
        assert_eq!(
            params.get("state").map(String::as_str),
            Some("state-abc-123")
        );
        assert_eq!(
            params.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(params.get("prompt").map(String::as_str), Some("consent"));
    }

    #[test]
    fn rejects_non_google_urls_before_opening_browser() {
        assert!(
            validate_google_auth_url("https://accounts.google.com/o/oauth2/v2/auth?a=1").is_ok()
        );
        assert!(validate_google_auth_url("http://accounts.google.com/o/oauth2/v2/auth").is_err());
        assert!(validate_google_auth_url("https://accounts.google.com.evil.example/auth").is_err());
        assert!(validate_google_auth_url("https://example.com/").is_err());
        assert!(validate_google_auth_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn verifies_oauth_state_strictly() {
        assert!(verify_oauth_state("abc123XYZ", "abc123XYZ"));
        assert!(!verify_oauth_state("abc123XYZ", "abc123XYz"));
        assert!(!verify_oauth_state("abc123XYZ", "abc123"));
        assert!(!verify_oauth_state("", ""));
    }

    #[test]
    fn parses_oauth_callback_request_lines() {
        assert_eq!(
            parse_oauth_callback_request_line(
                "GET /callback?code=4%2F0AfJoh&state=state_xyz HTTP/1.1"
            ),
            OAuthCallbackRequest::Authorized {
                code: "4/0AfJoh".to_string(),
                state: "state_xyz".to_string(),
            }
        );

        assert_eq!(
            parse_oauth_callback_request_line("GET /callback?error=access_denied HTTP/1.1"),
            OAuthCallbackRequest::Denied {
                error: "access_denied".to_string(),
            }
        );

        assert_eq!(
            parse_oauth_callback_request_line("GET /callback?state=only_state HTTP/1.1"),
            OAuthCallbackRequest::InvalidParams
        );

        assert_eq!(
            parse_oauth_callback_request_line("GET /favicon.ico HTTP/1.1"),
            OAuthCallbackRequest::OtherPath
        );
    }

    #[tokio::test]
    async fn loopback_listener_accepts_valid_callback_and_rejects_mismatched_state() {
        // 1) /favicon.ico は無視して /callback を受け取り、1回受け取ったら閉じること
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            await_oauth_callback(listener, "expected-state-1", Duration::from_secs(5)).await
        });

        // 先に /favicon.ico を送る
        let mut fav_client = TcpStream::connect(addr).await.expect("connect favicon");
        fav_client
            .write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .expect("write favicon");
        let mut fav_resp = String::new();
        fav_client
            .read_to_string(&mut fav_resp)
            .await
            .expect("read favicon");
        assert!(fav_resp.starts_with("HTTP/1.1 404"));

        // 続いて正規の /callback を送る
        let mut cb_client = TcpStream::connect(addr).await.expect("connect callback");
        cb_client
            .write_all(
                b"GET /callback?code=test-auth-code&state=expected-state-1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .expect("write callback");
        let mut cb_resp = String::new();
        cb_client
            .read_to_string(&mut cb_resp)
            .await
            .expect("read callback");
        assert!(cb_resp.starts_with("HTTP/1.1 200"));

        let code = server.await.expect("join").expect("認可コードが返ること");
        assert_eq!(code, "test-auth-code");

        // 2) state 不一致のときはエラーを返して即閉じること
        let listener2 = TcpListener::bind("127.0.0.1:0").await.expect("bind2");
        let addr2 = listener2.local_addr().expect("addr2");
        let server2 = tokio::spawn(async move {
            await_oauth_callback(listener2, "expected-state-2", Duration::from_secs(5)).await
        });

        let mut bad_client = TcpStream::connect(addr2).await.expect("connect bad");
        bad_client
            .write_all(
                b"GET /callback?code=test-code&state=wrong-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .expect("write bad");
        let mut bad_resp = String::new();
        bad_client
            .read_to_string(&mut bad_resp)
            .await
            .expect("read bad");
        assert!(bad_resp.starts_with("HTTP/1.1 400"));

        let err = server2
            .await
            .expect("join2")
            .expect_err("state不一致はエラー");
        assert!(err.contains("state"));
    }

    #[test]
    fn parses_gmail_api_list_and_get_json_responses_without_network() {
        let list_json = r#"{
            "messages": [
                { "id": "msg_1", "threadId": "t_1" },
                { "id": "msg_2", "threadId": "t_2" }
            ],
            "nextPageToken": "page_token_2",
            "resultSizeEstimate": 2
        }"#;
        let list = parse_gmail_list_response(list_json).expect("list JSON解析");
        assert_eq!(list.messages.as_ref().map(Vec::len), Some(2));
        assert_eq!(list.next_page_token.as_deref(), Some("page_token_2"));

        let empty_list = parse_gmail_list_response("{}").expect("空一覧JSON解析");
        assert!(empty_list.messages.is_none());
        assert!(empty_list.next_page_token.is_none());

        // ※想定の形式(実物未確認・架空データ)
        let body = "■利用日：2026/12/20 12:30\n■利用先：サンプルコーヒー\n■利用金額：480円\n";
        let encoded = URL_SAFE_NO_PAD.encode(body.as_bytes());
        let get_json = serde_json::json!({
            "id": "msg_1",
            "internalDate": "1797737400000",
            "payload": {
                "mimeType": "text/plain",
                "headers": [
                    { "name": "From", "value": "楽天カード <info@mail.rakuten-card.co.jp>" },
                    { "name": "Subject", "value": "カード利用のお知らせ" }
                ],
                "body": { "size": body.len(), "data": encoded }
            }
        })
        .to_string();

        let msg = parse_gmail_message_response(&get_json).expect("get JSON解析");
        let extracted = extract_email_from_gmail_message(&msg).expect("本文抽出");
        let usages = RakutenEmailParser
            .parse(&extracted.body)
            .expect("楽天メール解析");
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].shop_name, "サンプルコーヒー");
        assert_eq!(usages[0].amount, 480);
    }

    #[tokio::test]
    async fn manages_credentials_and_status_transitions_without_keychain() {
        let pool = open_in_memory().await.expect("メモリDB");
        let store = Arc::new(InMemorySecretStore::new());
        let manager = GmailManager::with_secret_store(store.clone());

        let s0 = manager.status(&pool).await.expect("初期状態");
        assert_eq!(s0.state, GmailConnectionState::Unconfigured);
        assert!(!s0.has_client_secret);

        let s1 = manager
            .save_credentials(&pool, "client-123", Some("secret-xyz"))
            .await
            .expect("認証情報保存");
        assert_eq!(s1.state, GmailConnectionState::Disconnected);
        assert_eq!(s1.client_id.as_deref(), Some("client-123"));
        assert!(s1.has_client_secret);

        // トークンをメモリシークレットストアに入れると Connected になる
        store
            .set(KEY_REFRESH_TOKEN, "dummy-refresh")
            .expect("トークン設定");
        let s2 = manager.status(&pool).await.expect("接続状態");
        assert_eq!(s2.state, GmailConnectionState::Connected);

        // クライアント ID 変更時は既存トークンがクリアされる
        let s3 = manager
            .save_credentials(&pool, "client-456", None)
            .await
            .expect("ID変更");
        assert_eq!(s3.state, GmailConnectionState::Disconnected);
        assert_eq!(s3.client_id.as_deref(), Some("client-456"));
        assert!(s3.has_client_secret);
        assert!(store.get(KEY_REFRESH_TOKEN).expect("get").is_none());
    }
}
