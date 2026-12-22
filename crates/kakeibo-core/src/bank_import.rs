//! 銀行 CSV の仮読み込み・取り込み・予定収入との突き合わせ・入金ルール管理。

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, SqlitePool};

use crate::bank_csv::{parse_bank_csv, BankCsvRow};
use crate::error::{KakeiboError, Result};
use crate::income::{
    get_income, validate_income_category, validate_income_memo, Income, IncomeSource, IncomeStatus,
    MAX_INCOME_NAME_LEN,
};
use crate::shop_name::normalize_shop_name;
use crate::time::{format_date, format_datetime, now_jst, parse_date_db, parse_datetime_db};

/// 取り込み可能な CSV ファイルサイズの上限(10MB)。
pub const MAX_BANK_CSV_BYTES: usize = 10 * 1024 * 1024;
/// 予定収入と銀行入金を突き合わせる際の日付許容差(前後 5 日以内)。
pub const PLANNED_MATCH_DAY_WINDOW: i64 = 5;

/// 銀行取引の種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BankTransactionKind {
    Deposit,
    Withdrawal,
}

impl BankTransactionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Deposit => "DEPOSIT",
            Self::Withdrawal => "WITHDRAWAL",
        }
    }
}

/// 入金の確認状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DepositReviewStatus {
    Pending,
    Income,
    Ignored,
}

impl DepositReviewStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Income => "INCOME",
            Self::Ignored => "IGNORED",
        }
    }
}

/// 入金ルールの動作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DepositRuleAction {
    Income,
    Ignore,
}

impl DepositRuleAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Income => "INCOME",
            Self::Ignore => "IGNORE",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "INCOME" => Ok(Self::Income),
            "IGNORE" => Ok(Self::Ignore),
            _ => Err(KakeiboError::DataIntegrity(
                "入金ルールの動作種別が不正です。".to_string(),
            )),
        }
    }
}

/// 銀行口座情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankAccount {
    pub id: i64,
    pub name: String,
    pub last_balance: Option<i64>,
    pub last_balance_on: Option<NaiveDate>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// 取り込み待ちの検出元(手動 / フォルダ監視)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BankCsvFoundBy {
    Manual,
    Watcher,
}

impl BankCsvFoundBy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "MANUAL",
            Self::Watcher => "WATCHER",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "MANUAL" => Ok(Self::Manual),
            "WATCHER" => Ok(Self::Watcher),
            _ => Err(KakeiboError::DataIntegrity(
                "銀行CSVの検出元の値が不正です。".to_string(),
            )),
        }
    }
}

/// フォルダ監視などで検出した銀行 CSV の取り込み待ち。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingBankCsvImport {
    pub id: i64,
    pub bank_account_id: i64,
    pub found_by: BankCsvFoundBy,
    pub created_at: DateTime<FixedOffset>,
    pub preview: BankCsvPreview,
}

/// CSV 仮読み込み(プレビュー)の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankCsvPreview {
    pub file_name: String,
    pub total_row_count: usize,
    pub new_row_count: usize,
    pub duplicate_row_count: usize,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    pub deposit_count: usize,
    pub deposit_total: i64,
    pub withdrawal_count: usize,
    pub withdrawal_total: i64,
    pub has_balance_column: bool,
    pub latest_balance: Option<i64>,
    pub latest_balance_on: Option<NaiveDate>,
}

/// CSV 本取り込みの結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankImportResult {
    pub import_id: i64,
    pub inserted_row_count: usize,
    pub skipped_row_count: usize,
    pub matched_planned_count: usize,
    pub rule_income_count: usize,
    pub rule_ignored_count: usize,
    pub confirmed_income_count: usize,
    pub pending_deposit_count: usize,
    pub updated_balance: Option<i64>,
    pub updated_balance_on: Option<NaiveDate>,
}

/// 未確認の入金明細。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDeposit {
    pub id: i64,
    pub bank_account_id: i64,
    pub bank_account_name: String,
    pub transacted_on: NaiveDate,
    pub amount: i64,
    pub description: String,
    pub description_normalized: String,
    pub balance: Option<i64>,
}

/// 未確認の入金を「収入にする」ための入力。
#[derive(Debug, Clone)]
pub struct ResolveDepositAsIncomeInput {
    pub bank_transaction_id: i64,
    pub category_id: i64,
    pub source_name: Option<String>,
    pub memo: Option<String>,
    pub save_rule: bool,
}

#[derive(Debug, FromRow)]
struct BankAccountRow {
    id: i64,
    name: String,
    last_balance: Option<i64>,
    last_balance_on: Option<String>,
    created_at: String,
    updated_at: String,
}

impl TryFrom<BankAccountRow> for BankAccount {
    type Error = KakeiboError;

    fn try_from(row: BankAccountRow) -> Result<Self> {
        let last_balance_on = match row.last_balance_on {
            Some(raw) => Some(parse_date_db(&raw)?),
            None => None,
        };
        Ok(Self {
            id: row.id,
            name: row.name,
            last_balance: row.last_balance,
            last_balance_on,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

#[derive(Debug, FromRow)]
struct PendingDepositRow {
    id: i64,
    bank_account_id: i64,
    bank_account_name: String,
    transacted_on: String,
    deposit: i64,
    description: String,
    description_normalized: String,
    balance: Option<i64>,
}

impl TryFrom<PendingDepositRow> for PendingDeposit {
    type Error = KakeiboError;

    fn try_from(row: PendingDepositRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            bank_account_id: row.bank_account_id,
            bank_account_name: row.bank_account_name,
            transacted_on: parse_date_db(&row.transacted_on)?,
            amount: row.deposit,
            description: row.description,
            description_normalized: row.description_normalized,
            balance: row.balance,
        })
    }
}

#[derive(Debug, FromRow)]
struct PlannedCandidateRow {
    id: i64,
    received_on: String,
    match_keyword: String,
}

#[derive(Debug, FromRow)]
struct DepositRuleRow {
    id: i64,
    keyword_normalized: String,
    action: String,
    category_id: Option<i64>,
}

#[derive(Debug, FromRow)]
struct BankTxForResolveRow {
    id: i64,
    transacted_on: String,
    deposit: i64,
    description: String,
    description_normalized: String,
    kind: String,
    review_status: Option<String>,
}

#[derive(Debug, FromRow)]
struct PendingBankImportHeaderRow {
    id: i64,
    bank_account_id: i64,
    file_name: String,
    file_hash: String,
    has_balance_column: i64,
    status: String,
    found_by: String,
    created_at: String,
}

#[derive(Debug, FromRow)]
struct PendingBankCsvRowRecord {
    transacted_on: String,
    deposit: i64,
    withdrawal: i64,
    description: String,
    balance: Option<i64>,
}

/// バイト列の SHA-256 を小文字 16 進文字列で返す。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// 既定の銀行口座(初期データ「ゆうちょ銀行」)を取得する。
pub async fn get_default_bank_account(pool: &SqlitePool) -> Result<BankAccount> {
    let row: Option<BankAccountRow> = sqlx::query_as(
        "SELECT id, name, last_balance, last_balance_on, created_at, updated_at \
         FROM bank_accounts ORDER BY id ASC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;

    let row =
        row.ok_or_else(|| KakeiboError::NotFound("銀行口座が見つかりませんでした。".to_string()))?;
    BankAccount::try_from(row)
}

/// ID で銀行口座を取得する。
pub async fn get_bank_account(pool: &SqlitePool, id: i64) -> Result<BankAccount> {
    let row: Option<BankAccountRow> = sqlx::query_as(
        "SELECT id, name, last_balance, last_balance_on, created_at, updated_at \
         FROM bank_accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定された銀行口座が見つかりません。".to_string())
    })?;
    BankAccount::try_from(row)
}

/// 登録済み銀行口座の一覧を返す。
pub async fn list_bank_accounts(pool: &SqlitePool) -> Result<Vec<BankAccount>> {
    let rows: Vec<BankAccountRow> = sqlx::query_as(
        "SELECT id, name, last_balance, last_balance_on, created_at, updated_at \
         FROM bank_accounts ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(BankAccount::try_from).collect()
}

/// 行ごとの正規化済み内容と重複判定キー(`row_key`)を計算する。
///
/// - 残高がある行: 口座・日付・入金額・出金額・内容(正規化)・残高 からハッシュを作る。
/// - 残高の列がない(またはその行の残高が空の)場合: ファイル内で同じキーが何件目かを含める。
struct PreparedRow {
    row: BankCsvRow,
    description_normalized: String,
    row_key: String,
}

fn prepare_rows(
    bank_account_id: i64,
    rows: Vec<BankCsvRow>,
    has_balance_column: bool,
) -> Vec<PreparedRow> {
    let mut occurrence_counts: HashMap<String, usize> = HashMap::new();
    let mut prepared = Vec::with_capacity(rows.len());

    for row in rows {
        let description_normalized = normalize_shop_name(&row.description);
        let date_str = format_date(row.transacted_on);

        let key_source = if has_balance_column {
            if let Some(bal) = row.balance {
                format!(
                    "{bank_account_id}\x1f{date_str}\x1f{}\x1f{}\x1f{description_normalized}\x1fB:{bal}",
                    row.deposit, row.withdrawal
                )
            } else {
                let base = format!(
                    "{bank_account_id}\x1f{date_str}\x1f{}\x1f{}\x1f{description_normalized}\x1fN",
                    row.deposit, row.withdrawal
                );
                let count = occurrence_counts.entry(base.clone()).or_insert(0);
                let idx = *count;
                *count += 1;
                format!("{base}\x1f#{idx}")
            }
        } else {
            let base = format!(
                "{bank_account_id}\x1f{date_str}\x1f{}\x1f{}\x1f{description_normalized}\x1fN",
                row.deposit, row.withdrawal
            );
            let count = occurrence_counts.entry(base.clone()).or_insert(0);
            let idx = *count;
            *count += 1;
            format!("{base}\x1f#{idx}")
        };

        let row_key = sha256_hex(key_source.as_bytes());
        prepared.push(PreparedRow {
            row,
            description_normalized,
            row_key,
        });
    }

    prepared
}

/// CSV 行列から「一番新しい日付の最後の行の残高」と日付を抽出する。
fn extract_latest_balance(rows: &[PreparedRow]) -> Option<(NaiveDate, i64)> {
    let mut latest_date: Option<NaiveDate> = None;
    let mut latest_balance: Option<i64> = None;

    for item in rows {
        let Some(bal) = item.row.balance else {
            continue;
        };
        let d = item.row.transacted_on;
        match latest_date {
            None => {
                latest_date = Some(d);
                latest_balance = Some(bal);
            }
            Some(prev) if d >= prev => {
                // 同じ日付の行が複数ある場合は、後ろに出現した行(最後の行)で上書きする
                latest_date = Some(d);
                latest_balance = Some(bal);
            }
            Some(_) => {}
        }
    }

    latest_date.zip(latest_balance)
}

/// 期間の開始日・終了日を求める。
fn extract_period(rows: &[PreparedRow]) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let mut start: Option<NaiveDate> = None;
    let mut end: Option<NaiveDate> = None;
    for item in rows {
        let d = item.row.transacted_on;
        start = Some(match start {
            Some(s) => s.min(d),
            None => d,
        });
        end = Some(match end {
            Some(e) => e.max(d),
            None => d,
        });
    }
    (start, end)
}

/// ファイルサイズとファイル名を検証する。
fn validate_file_input(file_name: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_BANK_CSV_BYTES {
        return Err(KakeiboError::Validation(
            "ファイルサイズが上限(10MB)を超えています。".to_string(),
        ));
    }
    let trimmed_name = file_name.trim();
    if trimmed_name.is_empty() {
        return Err(KakeiboError::Validation(
            "ファイル名が指定されていません。".to_string(),
        ));
    }
    Ok(trimmed_name.to_string())
}

/// 入金説明文から収入の入金元名を安全に作る(空欄・文字数超過を吸収)。
fn fallback_source_name(description: &str) -> String {
    let trimmed = description.trim();
    if trimmed.is_empty() {
        return "銀行入金".to_string();
    }
    let truncated: String = trimmed.chars().take(MAX_INCOME_NAME_LEN).collect();
    truncated
}

/// パース済み銀行 CSV 行列からプレビューを組み立てる。
async fn build_bank_csv_preview(
    pool: &SqlitePool,
    bank_account_id: i64,
    clean_name: String,
    rows: Vec<BankCsvRow>,
    has_balance_column: bool,
) -> Result<BankCsvPreview> {
    let prepared = prepare_rows(bank_account_id, rows, has_balance_column);
    let (period_start, period_end) = extract_period(&prepared);
    let latest = if has_balance_column {
        extract_latest_balance(&prepared)
    } else {
        None
    };

    let mut deposit_count = 0usize;
    let mut deposit_total = 0i64;
    let mut withdrawal_count = 0usize;
    let mut withdrawal_total = 0i64;
    let mut duplicate_row_count = 0usize;
    let mut seen_in_file: HashSet<String> = HashSet::new();

    for item in &prepared {
        if item.row.deposit > 0 {
            deposit_count += 1;
            deposit_total += item.row.deposit;
        } else if item.row.withdrawal > 0 {
            withdrawal_count += 1;
            withdrawal_total += item.row.withdrawal;
        }

        let exists_in_db: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM bank_transactions WHERE row_key = ?")
                .bind(&item.row_key)
                .fetch_one(pool)
                .await?;

        if exists_in_db > 0 || !seen_in_file.insert(item.row_key.clone()) {
            duplicate_row_count += 1;
        }
    }

    let total_row_count = prepared.len();
    let new_row_count = total_row_count.saturating_sub(duplicate_row_count);

    Ok(BankCsvPreview {
        file_name: clean_name,
        total_row_count,
        new_row_count,
        duplicate_row_count,
        period_start,
        period_end,
        deposit_count,
        deposit_total,
        withdrawal_count,
        withdrawal_total,
        has_balance_column,
        latest_balance: latest.map(|(_, b)| b),
        latest_balance_on: latest.map(|(d, _)| d),
    })
}

/// 銀行 CSV を仮読み込み(プレビュー)する。
///
/// 同じファイル(SHA-256 一致)が取り込み済みの場合はエラーを返す。
pub async fn preview_bank_csv(
    pool: &SqlitePool,
    bank_account_id: i64,
    file_name: &str,
    bytes: &[u8],
) -> Result<BankCsvPreview> {
    let clean_name = validate_file_input(file_name, bytes)?;
    let _account = get_bank_account(pool, bank_account_id).await?;

    let file_hash = sha256_hex(bytes);
    let already_imported: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bank_imports WHERE file_hash = ?")
            .bind(&file_hash)
            .fetch_one(pool)
            .await?;
    if already_imported > 0 {
        return Err(KakeiboError::Conflict(
            "このファイルは取り込み済みです。".to_string(),
        ));
    }

    let parsed = parse_bank_csv(bytes)?;
    build_bank_csv_preview(
        pool,
        bank_account_id,
        clean_name,
        parsed.rows,
        parsed.has_balance_column,
    )
    .await
}

/// 挿入された新規入金行の情報(突き合わせ・ルール適用用)。
struct InsertedDeposit {
    id: i64,
    transacted_on: NaiveDate,
    amount: i64,
    description: String,
    description_normalized: String,
}

/// 銀行 CSV を取り込み、残高更新・予定収入との突き合わせ・ルール適用を 1 トランザクションで行う。
pub async fn import_bank_csv(
    pool: &SqlitePool,
    bank_account_id: i64,
    file_name: &str,
    bytes: &[u8],
) -> Result<BankImportResult> {
    let clean_name = validate_file_input(file_name, bytes)?;
    let file_hash = sha256_hex(bytes);
    let parsed = parse_bank_csv(bytes)?;

    let now = format_datetime(now_jst());
    let mut tx = pool.begin().await?;
    let result = import_parsed_bank_csv_in_tx(
        &mut tx,
        bank_account_id,
        &clean_name,
        &file_hash,
        parsed.rows,
        parsed.has_balance_column,
        &now,
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// トランザクション内で銀行 CSV を本取り込みする共通処理。
async fn import_parsed_bank_csv_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    bank_account_id: i64,
    clean_name: &str,
    file_hash: &str,
    rows: Vec<BankCsvRow>,
    has_balance_column: bool,
    now: &str,
) -> Result<BankImportResult> {
    let prepared = prepare_rows(bank_account_id, rows, has_balance_column);
    let (period_start, period_end) = extract_period(&prepared);
    let latest_balance_in_csv = if has_balance_column {
        extract_latest_balance(&prepared)
    } else {
        None
    };

    // 口座存在確認と既存残高日付の取得
    let account_row: Option<BankAccountRow> = sqlx::query_as(
        "SELECT id, name, last_balance, last_balance_on, created_at, updated_at \
         FROM bank_accounts WHERE id = ?",
    )
    .bind(bank_account_id)
    .fetch_optional(&mut **tx)
    .await?;
    let account = match account_row {
        Some(row) => BankAccount::try_from(row)?,
        None => {
            return Err(KakeiboError::NotFound(
                "指定された銀行口座が見つかりません。".to_string(),
            ));
        }
    };

    // ファイル重複チェック
    let already_imported: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bank_imports WHERE file_hash = ?")
            .bind(file_hash)
            .fetch_one(&mut **tx)
            .await?;
    if already_imported > 0 {
        return Err(KakeiboError::Conflict(
            "このファイルは取り込み済みです。".to_string(),
        ));
    }

    // bank_imports 登録
    let row_count_i64 = i64::try_from(prepared.len())
        .map_err(|_| KakeiboError::Validation("CSV の行数が上限を超えています。".to_string()))?;
    let import_res = sqlx::query(
        "INSERT INTO bank_imports (\
            bank_account_id, file_name, file_hash, row_count, period_start, period_end, imported_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(bank_account_id)
    .bind(clean_name)
    .bind(file_hash)
    .bind(row_count_i64)
    .bind(period_start.map(format_date))
    .bind(period_end.map(format_date))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let import_id = import_res.last_insert_rowid();

    // 新しい行だけを bank_transactions へ挿入
    let mut inserted_row_count = 0usize;
    let mut skipped_row_count = 0usize;
    let mut inserted_deposits: Vec<InsertedDeposit> = Vec::new();
    let mut seen_in_file: HashSet<String> = HashSet::new();

    for item in &prepared {
        let exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM bank_transactions WHERE row_key = ?")
                .bind(&item.row_key)
                .fetch_one(&mut **tx)
                .await?;
        if exists > 0 || !seen_in_file.insert(item.row_key.clone()) {
            skipped_row_count += 1;
            continue;
        }

        let is_deposit = item.row.deposit > 0;
        let kind = if is_deposit {
            BankTransactionKind::Deposit
        } else {
            BankTransactionKind::Withdrawal
        };
        let review_status = if is_deposit {
            Some(DepositReviewStatus::Pending.as_str())
        } else {
            None
        };

        let tx_res = sqlx::query(
            "INSERT INTO bank_transactions (\
                bank_account_id, bank_import_id, transacted_on, deposit, withdrawal, \
                description, description_normalized, balance, row_key, kind, review_status, created_at\
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(bank_account_id)
        .bind(import_id)
        .bind(format_date(item.row.transacted_on))
        .bind(item.row.deposit)
        .bind(item.row.withdrawal)
        .bind(&item.row.description)
        .bind(&item.description_normalized)
        .bind(item.row.balance)
        .bind(&item.row_key)
        .bind(kind.as_str())
        .bind(review_status)
        .bind(now)
        .execute(&mut **tx)
        .await?;

        inserted_row_count += 1;
        if is_deposit {
            inserted_deposits.push(InsertedDeposit {
                id: tx_res.last_insert_rowid(),
                transacted_on: item.row.transacted_on,
                amount: item.row.deposit,
                description: item.row.description.clone(),
                description_normalized: item.description_normalized.clone(),
            });
        }
    }

    // 口座残高の更新(残高列があり、既存残高より古くない場合のみ更新)
    let mut updated_balance = None;
    let mut updated_balance_on = None;
    if let Some((latest_date, latest_bal)) = latest_balance_in_csv {
        let should_update = match account.last_balance_on {
            None => true,
            Some(existing_date) => latest_date >= existing_date,
        };
        if should_update {
            sqlx::query(
                "UPDATE bank_accounts \
                 SET last_balance = ?, last_balance_on = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(latest_bal)
            .bind(format_date(latest_date))
            .bind(now)
            .bind(bank_account_id)
            .execute(&mut **tx)
            .await?;
            updated_balance = Some(latest_bal);
            updated_balance_on = Some(latest_date);
        }
    }

    // a. 予定(PLANNED)の収入との突き合わせ(キーワード一致 + 前後5日以内、近い順に1対1)
    let planned_rows: Vec<PlannedCandidateRow> = sqlx::query_as(
        "SELECT i.id, i.received_on, r.match_keyword \
         FROM incomes i \
         INNER JOIN recurring_incomes r ON r.id = i.recurring_income_id \
         WHERE i.status = ? AND r.match_keyword IS NOT NULL AND trim(r.match_keyword) != ''",
    )
    .bind(IncomeStatus::Planned.as_str())
    .fetch_all(&mut **tx)
    .await?;

    struct PlannedCandidate {
        id: i64,
        received_on: NaiveDate,
        keyword_normalized: String,
    }

    let mut planned_candidates = Vec::new();
    for row in planned_rows {
        let kw = normalize_shop_name(&row.match_keyword);
        if kw.is_empty() {
            continue;
        }
        planned_candidates.push(PlannedCandidate {
            id: row.id,
            received_on: parse_date_db(&row.received_on)?,
            keyword_normalized: kw,
        });
    }

    // 候補ペア (日付差, 入金日, 入金ID, 予定ID, 入金インデックス)
    let mut match_pairs: Vec<(i64, NaiveDate, i64, i64, usize)> = Vec::new();
    for (dep_idx, dep) in inserted_deposits.iter().enumerate() {
        if dep.description_normalized.is_empty() {
            continue;
        }
        for planned in &planned_candidates {
            if !dep
                .description_normalized
                .contains(&planned.keyword_normalized)
            {
                continue;
            }
            let diff = (dep.transacted_on - planned.received_on).num_days().abs();
            if diff <= PLANNED_MATCH_DAY_WINDOW {
                match_pairs.push((diff, dep.transacted_on, dep.id, planned.id, dep_idx));
            }
        }
    }

    // 近い順にソートし、1対1で割り当てる
    match_pairs.sort_by_key(|&(diff, dep_date, dep_id, planned_id, _)| {
        (diff, dep_date, dep_id, planned_id)
    });

    let mut matched_deposit_indices: HashSet<usize> = HashSet::new();
    let mut matched_planned_ids: HashSet<i64> = HashSet::new();

    for (_, _, _, planned_id, dep_idx) in match_pairs {
        if matched_deposit_indices.contains(&dep_idx) || matched_planned_ids.contains(&planned_id) {
            continue;
        }
        let dep = &inserted_deposits[dep_idx];
        sqlx::query(
            "UPDATE incomes \
             SET status = ?, received_on = ?, amount = ?, source = ?, \
                 bank_transaction_id = ?, updated_at = ? \
             WHERE id = ?",
        )
        .bind(IncomeStatus::Confirmed.as_str())
        .bind(format_date(dep.transacted_on))
        .bind(dep.amount)
        .bind(IncomeSource::BankCsv.as_str())
        .bind(dep.id)
        .bind(now)
        .bind(planned_id)
        .execute(&mut **tx)
        .await?;

        sqlx::query("UPDATE bank_transactions SET review_status = ? WHERE id = ?")
            .bind(DepositReviewStatus::Income.as_str())
            .bind(dep.id)
            .execute(&mut **tx)
            .await?;

        matched_deposit_indices.insert(dep_idx);
        matched_planned_ids.insert(planned_id);
    }

    let matched_planned_count = matched_deposit_indices.len();

    // b. 予定と対応しなかった入金に deposit_rules を当てはめる
    let rule_rows: Vec<DepositRuleRow> =
        sqlx::query_as("SELECT id, keyword_normalized, action, category_id FROM deposit_rules")
            .fetch_all(&mut **tx)
            .await?;

    struct LoadedRule {
        id: i64,
        keyword_normalized: String,
        action: DepositRuleAction,
        category_id: Option<i64>,
    }

    let mut rules: Vec<LoadedRule> = Vec::with_capacity(rule_rows.len());
    for r in rule_rows {
        rules.push(LoadedRule {
            id: r.id,
            keyword_normalized: r.keyword_normalized,
            action: DepositRuleAction::parse_db(&r.action)?,
            category_id: r.category_id,
        });
    }
    // より具体的な(文字数が長い)キーワードを優先、同じ長さなら ID 昇順
    rules.sort_by(|a, b| {
        b.keyword_normalized
            .chars()
            .count()
            .cmp(&a.keyword_normalized.chars().count())
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut rule_income_count = 0usize;
    let mut rule_ignored_count = 0usize;
    let mut pending_deposit_count = 0usize;

    for (dep_idx, dep) in inserted_deposits.iter().enumerate() {
        if matched_deposit_indices.contains(&dep_idx) {
            continue;
        }

        let matched_rule = if dep.description_normalized.is_empty() {
            None
        } else {
            rules.iter().find(|rule| {
                !rule.keyword_normalized.is_empty()
                    && dep
                        .description_normalized
                        .contains(&rule.keyword_normalized)
            })
        };

        match matched_rule {
            Some(rule) => match rule.action {
                DepositRuleAction::Income => {
                    let Some(category_id) = rule.category_id else {
                        return Err(KakeiboError::DataIntegrity(
                            "入金ルールのカテゴリが設定されていません。".to_string(),
                        ));
                    };
                    let source_name = fallback_source_name(&dep.description);
                    sqlx::query(
                        "INSERT INTO incomes (\
                            received_on, amount, source_name, category_id, status, source, \
                            recurring_income_id, planned_year_month, bank_transaction_id, memo, \
                            created_at, updated_at, discarded_at\
                         ) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, NULL, ?, ?, NULL)",
                    )
                    .bind(format_date(dep.transacted_on))
                    .bind(dep.amount)
                    .bind(&source_name)
                    .bind(category_id)
                    .bind(IncomeStatus::Confirmed.as_str())
                    .bind(IncomeSource::BankCsv.as_str())
                    .bind(dep.id)
                    .bind(now)
                    .bind(now)
                    .execute(&mut **tx)
                    .await?;

                    sqlx::query("UPDATE bank_transactions SET review_status = ? WHERE id = ?")
                        .bind(DepositReviewStatus::Income.as_str())
                        .bind(dep.id)
                        .execute(&mut **tx)
                        .await?;

                    rule_income_count += 1;
                }
                DepositRuleAction::Ignore => {
                    sqlx::query("UPDATE bank_transactions SET review_status = ? WHERE id = ?")
                        .bind(DepositReviewStatus::Ignored.as_str())
                        .bind(dep.id)
                        .execute(&mut **tx)
                        .await?;

                    rule_ignored_count += 1;
                }
            },
            None => {
                // c. 残りは PENDING のまま
                pending_deposit_count += 1;
            }
        }
    }

    Ok(BankImportResult {
        import_id,
        inserted_row_count,
        skipped_row_count,
        matched_planned_count,
        rule_income_count,
        rule_ignored_count,
        confirmed_income_count: matched_planned_count + rule_income_count,
        pending_deposit_count,
        updated_balance,
        updated_balance_on,
    })
}

/// 銀行 CSV を取り込み待ち(`PENDING`)として保存する(主にフォルダ監視から呼ぶ)。
pub async fn stage_bank_csv(
    pool: &SqlitePool,
    bank_account_id: i64,
    file_name: &str,
    bytes: &[u8],
    found_by: BankCsvFoundBy,
) -> Result<PendingBankCsvImport> {
    let clean_name = validate_file_input(file_name, bytes)?;
    let _account = get_bank_account(pool, bank_account_id).await?;
    let file_hash = sha256_hex(bytes);

    let parsed = parse_bank_csv(bytes)?;
    let has_balance_flag: i64 = if parsed.has_balance_column { 1 } else { 0 };
    let now = format_datetime(now_jst());

    let mut tx = pool.begin().await?;

    let already_imported: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bank_imports WHERE file_hash = ?")
            .bind(&file_hash)
            .fetch_one(&mut *tx)
            .await?;
    if already_imported > 0 {
        return Err(KakeiboError::Conflict(
            "このファイルは取り込み済みです。".to_string(),
        ));
    }

    let existing_pending: Option<(i64, String)> =
        sqlx::query_as("SELECT id, status FROM pending_bank_csv_imports WHERE file_hash = ?")
            .bind(&file_hash)
            .fetch_optional(&mut *tx)
            .await?;

    let pending_id = match existing_pending {
        Some((id, status)) => {
            if status == "CANCELLED" && found_by == BankCsvFoundBy::Manual {
                sqlx::query("DELETE FROM pending_bank_csv_rows WHERE pending_import_id = ?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "UPDATE pending_bank_csv_imports \
                     SET bank_account_id = ?, file_name = ?, has_balance_column = ?, \
                         status = 'PENDING', found_by = ?, created_at = ?, imported_at = NULL \
                     WHERE id = ?",
                )
                .bind(bank_account_id)
                .bind(&clean_name)
                .bind(has_balance_flag)
                .bind(found_by.as_str())
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                id
            } else {
                return Err(KakeiboError::Conflict(
                    "このファイルはすでに取り込み待ち、または取り込み済みです。".to_string(),
                ));
            }
        }
        None => {
            let res = sqlx::query(
                "INSERT INTO pending_bank_csv_imports (\
                    bank_account_id, file_name, file_hash, has_balance_column, \
                    status, found_by, created_at, imported_at\
                 ) VALUES (?, ?, ?, ?, 'PENDING', ?, ?, NULL)",
            )
            .bind(bank_account_id)
            .bind(&clean_name)
            .bind(&file_hash)
            .bind(has_balance_flag)
            .bind(found_by.as_str())
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            res.last_insert_rowid()
        }
    };

    for row in &parsed.rows {
        sqlx::query(
            "INSERT INTO pending_bank_csv_rows (\
                pending_import_id, transacted_on, deposit, withdrawal, description, balance\
             ) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(pending_id)
        .bind(format_date(row.transacted_on))
        .bind(row.deposit)
        .bind(row.withdrawal)
        .bind(&row.description)
        .bind(row.balance)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    let preview = build_bank_csv_preview(
        pool,
        bank_account_id,
        clean_name,
        parsed.rows,
        parsed.has_balance_column,
    )
    .await?;

    Ok(PendingBankCsvImport {
        id: pending_id,
        bank_account_id,
        found_by,
        created_at: parse_datetime_db(&now)?,
        preview,
    })
}

/// 取り込み待ち(`PENDING`)の銀行 CSV 一覧を返す。
pub async fn list_pending_bank_csv_imports(pool: &SqlitePool) -> Result<Vec<PendingBankCsvImport>> {
    let headers: Vec<PendingBankImportHeaderRow> = sqlx::query_as(
        "SELECT id, bank_account_id, file_name, file_hash, has_balance_column, \
                status, found_by, created_at \
         FROM pending_bank_csv_imports \
         WHERE status = 'PENDING' \
         ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(pool)
    .await?;

    let mut result = Vec::with_capacity(headers.len());
    for header in headers {
        let row_records: Vec<PendingBankCsvRowRecord> = sqlx::query_as(
            "SELECT transacted_on, deposit, withdrawal, description, balance \
             FROM pending_bank_csv_rows \
             WHERE pending_import_id = ? \
             ORDER BY id ASC",
        )
        .bind(header.id)
        .fetch_all(pool)
        .await?;

        let mut rows = Vec::with_capacity(row_records.len());
        for rec in row_records {
            rows.push(BankCsvRow {
                transacted_on: parse_date_db(&rec.transacted_on)?,
                deposit: rec.deposit,
                withdrawal: rec.withdrawal,
                description: rec.description,
                balance: rec.balance,
            });
        }

        let has_balance_column = header.has_balance_column != 0;
        let preview = build_bank_csv_preview(
            pool,
            header.bank_account_id,
            header.file_name,
            rows,
            has_balance_column,
        )
        .await?;

        result.push(PendingBankCsvImport {
            id: header.id,
            bank_account_id: header.bank_account_id,
            found_by: BankCsvFoundBy::parse_db(&header.found_by)?,
            created_at: parse_datetime_db(&header.created_at)?,
            preview,
        });
    }

    Ok(result)
}

/// 取り込み待ちの銀行 CSV を本取り込みし、一時行を削除する(1トランザクション)。
pub async fn commit_pending_bank_csv_import(
    pool: &SqlitePool,
    pending_import_id: i64,
) -> Result<BankImportResult> {
    let now = format_datetime(now_jst());
    let mut tx = pool.begin().await?;

    let header: Option<PendingBankImportHeaderRow> = sqlx::query_as(
        "SELECT id, bank_account_id, file_name, file_hash, has_balance_column, \
                status, found_by, created_at \
         FROM pending_bank_csv_imports WHERE id = ?",
    )
    .bind(pending_import_id)
    .fetch_optional(&mut *tx)
    .await?;

    let header = header.ok_or_else(|| {
        KakeiboError::NotFound("指定された取り込み待ちが見つかりません。".to_string())
    })?;
    if header.status != "PENDING" {
        return Err(KakeiboError::Conflict(
            "この銀行CSVはすでに処理済みです。".to_string(),
        ));
    }

    let row_records: Vec<PendingBankCsvRowRecord> = sqlx::query_as(
        "SELECT transacted_on, deposit, withdrawal, description, balance \
         FROM pending_bank_csv_rows \
         WHERE pending_import_id = ? \
         ORDER BY id ASC",
    )
    .bind(pending_import_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut rows = Vec::with_capacity(row_records.len());
    for rec in row_records {
        rows.push(BankCsvRow {
            transacted_on: parse_date_db(&rec.transacted_on)?,
            deposit: rec.deposit,
            withdrawal: rec.withdrawal,
            description: rec.description,
            balance: rec.balance,
        });
    }

    let result = import_parsed_bank_csv_in_tx(
        &mut tx,
        header.bank_account_id,
        &header.file_name,
        &header.file_hash,
        rows,
        header.has_balance_column != 0,
        &now,
    )
    .await?;

    sqlx::query("DELETE FROM pending_bank_csv_rows WHERE pending_import_id = ?")
        .bind(pending_import_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "UPDATE pending_bank_csv_imports SET status = 'IMPORTED', imported_at = ? WHERE id = ?",
    )
    .bind(&now)
    .bind(pending_import_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(result)
}

/// 取り込み待ちの銀行 CSV を取り消し、一時行を削除する。
pub async fn cancel_pending_bank_csv_import(
    pool: &SqlitePool,
    pending_import_id: i64,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM pending_bank_csv_imports WHERE id = ?")
            .bind(pending_import_id)
            .fetch_optional(&mut *tx)
            .await?;

    let status = status.ok_or_else(|| {
        KakeiboError::NotFound("指定された取り込み待ちが見つかりません。".to_string())
    })?;
    if status != "PENDING" {
        return Err(KakeiboError::Conflict(
            "この銀行CSVはすでに処理済みです。".to_string(),
        ));
    }

    sqlx::query("DELETE FROM pending_bank_csv_rows WHERE pending_import_id = ?")
        .bind(pending_import_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE pending_bank_csv_imports SET status = 'CANCELLED' WHERE id = ?")
        .bind(pending_import_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

/// 未確認(`PENDING`)の入金一覧を新しい日付順で返す。
pub async fn list_pending_deposits(
    pool: &SqlitePool,
    bank_account_id: Option<i64>,
) -> Result<Vec<PendingDeposit>> {
    let rows: Vec<PendingDepositRow> = match bank_account_id {
        Some(account_id) => {
            sqlx::query_as(
                "SELECT bt.id, bt.bank_account_id, ba.name AS bank_account_name, \
                        bt.transacted_on, bt.deposit, bt.description, \
                        bt.description_normalized, bt.balance \
                 FROM bank_transactions bt \
                 INNER JOIN bank_accounts ba ON ba.id = bt.bank_account_id \
                 WHERE bt.kind = ? AND bt.review_status = ? AND bt.bank_account_id = ? \
                 ORDER BY bt.transacted_on DESC, bt.id DESC",
            )
            .bind(BankTransactionKind::Deposit.as_str())
            .bind(DepositReviewStatus::Pending.as_str())
            .bind(account_id)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT bt.id, bt.bank_account_id, ba.name AS bank_account_name, \
                        bt.transacted_on, bt.deposit, bt.description, \
                        bt.description_normalized, bt.balance \
                 FROM bank_transactions bt \
                 INNER JOIN bank_accounts ba ON ba.id = bt.bank_account_id \
                 WHERE bt.kind = ? AND bt.review_status = ? \
                 ORDER BY bt.transacted_on DESC, bt.id DESC",
            )
            .bind(BankTransactionKind::Deposit.as_str())
            .bind(DepositReviewStatus::Pending.as_str())
            .fetch_all(pool)
            .await?
        }
    };

    rows.into_iter().map(PendingDeposit::try_from).collect()
}

/// 未確認(`PENDING`)の入金件数を返す。
pub async fn count_pending_deposits(pool: &SqlitePool) -> Result<i64> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bank_transactions WHERE kind = ? AND review_status = ?",
    )
    .bind(BankTransactionKind::Deposit.as_str())
    .bind(DepositReviewStatus::Pending.as_str())
    .fetch_one(pool)
    .await?;
    Ok(count)
}

/// 未確認の入金を「収入にする」(確定の収入を作成し、希望があればルールに保存する)。
pub async fn resolve_deposit_as_income(
    pool: &SqlitePool,
    input: ResolveDepositAsIncomeInput,
) -> Result<Income> {
    let category_id = validate_income_category(pool, input.category_id).await?;
    let memo = validate_income_memo(input.memo.as_deref())?;
    let custom_source_name = match input.source_name {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_INCOME_NAME_LEN {
                return Err(KakeiboError::Validation(format!(
                    "入金元は {MAX_INCOME_NAME_LEN} 文字以内で入力してください。"
                )));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let now = format_datetime(now_jst());
    let mut tx = pool.begin().await?;

    let row: Option<BankTxForResolveRow> = sqlx::query_as(
        "SELECT id, transacted_on, deposit, description, description_normalized, kind, review_status \
         FROM bank_transactions WHERE id = ?",
    )
    .bind(input.bank_transaction_id)
    .fetch_optional(&mut *tx)
    .await?;

    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定された銀行明細が見つかりません。".to_string())
    })?;

    if row.kind != BankTransactionKind::Deposit.as_str() {
        return Err(KakeiboError::Conflict(
            "入金の明細のみ処理できます。".to_string(),
        ));
    }
    if row.review_status.as_deref() != Some(DepositReviewStatus::Pending.as_str()) {
        return Err(KakeiboError::Conflict(
            "この入金はすでに処理済みです。".to_string(),
        ));
    }

    let source_name = custom_source_name.unwrap_or_else(|| fallback_source_name(&row.description));

    let inserted = sqlx::query(
        "INSERT INTO incomes (\
            received_on, amount, source_name, category_id, status, source, \
            recurring_income_id, planned_year_month, bank_transaction_id, memo, \
            created_at, updated_at, discarded_at\
         ) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, ?, ?, ?, NULL)",
    )
    .bind(&row.transacted_on)
    .bind(row.deposit)
    .bind(&source_name)
    .bind(category_id)
    .bind(IncomeStatus::Confirmed.as_str())
    .bind(IncomeSource::BankCsv.as_str())
    .bind(row.id)
    .bind(&memo)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    let income_id = inserted.last_insert_rowid();

    sqlx::query("UPDATE bank_transactions SET review_status = ? WHERE id = ?")
        .bind(DepositReviewStatus::Income.as_str())
        .bind(row.id)
        .execute(&mut *tx)
        .await?;

    if input.save_rule && !row.description_normalized.is_empty() {
        sqlx::query(
            "INSERT INTO deposit_rules (keyword_normalized, action, category_id, created_at) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT(keyword_normalized) DO UPDATE SET \
                action = excluded.action, category_id = excluded.category_id",
        )
        .bind(&row.description_normalized)
        .bind(DepositRuleAction::Income.as_str())
        .bind(category_id)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    get_income(pool, income_id).await
}

/// 未確認の入金を「収入ではない」(IGNORED)にし、希望があればルールに保存する。
pub async fn resolve_deposit_as_ignored(
    pool: &SqlitePool,
    bank_transaction_id: i64,
    save_rule: bool,
) -> Result<()> {
    let now = format_datetime(now_jst());
    let mut tx = pool.begin().await?;

    let row: Option<BankTxForResolveRow> = sqlx::query_as(
        "SELECT id, transacted_on, deposit, description, description_normalized, kind, review_status \
         FROM bank_transactions WHERE id = ?",
    )
    .bind(bank_transaction_id)
    .fetch_optional(&mut *tx)
    .await?;

    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定された銀行明細が見つかりません。".to_string())
    })?;

    if row.kind != BankTransactionKind::Deposit.as_str() {
        return Err(KakeiboError::Conflict(
            "入金の明細のみ処理できます。".to_string(),
        ));
    }
    if row.review_status.as_deref() != Some(DepositReviewStatus::Pending.as_str()) {
        return Err(KakeiboError::Conflict(
            "この入金はすでに処理済みです。".to_string(),
        ));
    }

    sqlx::query("UPDATE bank_transactions SET review_status = ? WHERE id = ?")
        .bind(DepositReviewStatus::Ignored.as_str())
        .bind(row.id)
        .execute(&mut *tx)
        .await?;

    if save_rule && !row.description_normalized.is_empty() {
        sqlx::query(
            "INSERT INTO deposit_rules (keyword_normalized, action, category_id, created_at) \
             VALUES (?, ?, NULL, ?) \
             ON CONFLICT(keyword_normalized) DO UPDATE SET \
                action = excluded.action, category_id = NULL",
        )
        .bind(&row.description_normalized)
        .bind(DepositRuleAction::Ignore.as_str())
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::income::{
        create_recurring_income, generate_planned_incomes_for_month, list_monthly_incomes,
        BusinessDayShiftRule, CreateRecurringIncomeInput,
    };

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn income_categories(pool: &SqlitePool) -> Vec<crate::category::Category> {
        list_categories(pool, Some(CategoryKind::Income), false)
            .await
            .expect("収入カテゴリ一覧")
    }

    #[tokio::test]
    async fn previews_imports_updates_balance_and_prevents_duplicates() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let account = get_default_bank_account(&pool)
            .await
            .expect("初期口座ゆうちょ銀行が存在すること");
        assert_eq!(account.name, "ゆうちょ銀行");
        assert_eq!(account.last_balance, None);

        // ※想定形式の架空 CSV(同じ日に同じ額・同じ内容で残高が違う2件を含む)
        let csv_part1 = "\
取引日,受入金額,払出金額,詳細1,詳細2,現在高\n\
2026/12/10,10000,,フリコミ,テストA,210000\n\
2026/12/10,10000,,フリコミ,テストA,220000\n\
2026/12/15,,5000,カードヒキオトシ,,215000\n";

        let preview1 = preview_bank_csv(&pool, account.id, "dec_1.csv", csv_part1.as_bytes())
            .await
            .expect("プレビュー成功");
        assert_eq!(preview1.total_row_count, 3);
        assert_eq!(preview1.new_row_count, 3);
        assert_eq!(preview1.duplicate_row_count, 0);
        assert_eq!(preview1.period_start, Some(ymd(2026, 12, 10)));
        assert_eq!(preview1.period_end, Some(ymd(2026, 12, 15)));
        assert_eq!(preview1.deposit_count, 2);
        assert_eq!(preview1.deposit_total, 20_000);
        assert_eq!(preview1.withdrawal_count, 1);
        assert_eq!(preview1.withdrawal_total, 5_000);
        assert_eq!(preview1.latest_balance, Some(215_000));
        assert_eq!(preview1.latest_balance_on, Some(ymd(2026, 12, 15)));

        let result1 = import_bank_csv(&pool, account.id, "dec_1.csv", csv_part1.as_bytes())
            .await
            .expect("取り込み成功");
        assert_eq!(result1.inserted_row_count, 3);
        assert_eq!(result1.skipped_row_count, 0);
        assert_eq!(result1.pending_deposit_count, 2);
        assert_eq!(result1.updated_balance, Some(215_000));
        assert_eq!(result1.updated_balance_on, Some(ymd(2026, 12, 15)));

        // 同じファイル(ハッシュ一致)はプレビューも取り込みもエラー
        let dup_preview =
            preview_bank_csv(&pool, account.id, "dec_1_copy.csv", csv_part1.as_bytes())
                .await
                .expect_err("同じファイルはエラー");
        assert!(matches!(dup_preview, KakeiboError::Conflict(_)));
        assert_eq!(
            dup_preview.user_message(),
            "このファイルは取り込み済みです。"
        );

        let dup_import = import_bank_csv(&pool, account.id, "dec_1_copy.csv", csv_part1.as_bytes())
            .await
            .expect_err("同じファイルは取り込みもエラー");
        assert!(matches!(dup_import, KakeiboError::Conflict(_)));

        // 期間が重なる別ファイル: 既出の2行はスキップ、新しい1行だけ取り込む
        let csv_part2 = "\
取引日,受入金額,払出金額,詳細1,詳細2,現在高\n\
2026/12/10,10000,,フリコミ,テストA,220000\n\
2026/12/15,,5000,カードヒキオトシ,,215000\n\
2026/12/20,,3000,ヒキオトシ,デンキ,212000\n\
2026/12/20,5000,,フリコミ,テストB,217000\n";

        let preview2 = preview_bank_csv(&pool, account.id, "dec_2.csv", csv_part2.as_bytes())
            .await
            .expect("重なりCSVのプレビュー");
        assert_eq!(preview2.total_row_count, 4);
        assert_eq!(preview2.duplicate_row_count, 2);
        assert_eq!(preview2.new_row_count, 2);
        // 12/20 の最後の行の残高が 217000
        assert_eq!(preview2.latest_balance, Some(217_000));
        assert_eq!(preview2.latest_balance_on, Some(ymd(2026, 12, 20)));

        let result2 = import_bank_csv(&pool, account.id, "dec_2.csv", csv_part2.as_bytes())
            .await
            .expect("重なりCSVの取り込み");
        assert_eq!(result2.inserted_row_count, 2);
        assert_eq!(result2.skipped_row_count, 2);
        assert_eq!(result2.updated_balance, Some(217_000));

        // 過去期間の CSV を後から取り込んでも、より新しい残高を上書きしない
        let csv_older = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/11/25,200000,,キュウヨ,200000\n";
        let result3 = import_bank_csv(&pool, account.id, "nov.csv", csv_older.as_bytes())
            .await
            .expect("過去月CSVの取り込み");
        assert_eq!(result3.updated_balance, None);
        let updated_acc = get_bank_account(&pool, account.id).await.expect("口座取得");
        assert_eq!(updated_acc.last_balance, Some(217_000));
        assert_eq!(updated_acc.last_balance_on, Some(ymd(2026, 12, 20)));

        // 出金行も review_status=NULL で保存されている
        let withdrawal_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM bank_transactions WHERE kind = 'WITHDRAWAL' AND review_status IS NULL",
        )
        .fetch_one(&pool)
        .await
        .expect("出金件数取得");
        assert_eq!(withdrawal_count, 2);
    }

    #[tokio::test]
    async fn matches_planned_incomes_within_5_days_one_to_one_by_closest_date() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let account = get_default_bank_account(&pool).await.expect("口座");
        let cats = income_categories(&pool).await;
        let salary_id = cats[0].id;

        // 同じキーワード「サンプル」を持つ2つの定期収入(10日と13日)
        create_recurring_income(
            &pool,
            CreateRecurringIncomeInput {
                name: "定期A".to_string(),
                amount: 100_000,
                day_of_month: 10,
                category_id: salary_id,
                match_keyword: Some("ｻﾝﾌﾟﾙ".to_string()),
                shift_rule: BusinessDayShiftRule::Before,
            },
        )
        .await
        .expect("定期A");

        create_recurring_income(
            &pool,
            CreateRecurringIncomeInput {
                name: "定期B".to_string(),
                amount: 150_000,
                day_of_month: 14,
                category_id: salary_id,
                match_keyword: Some("サンプル".to_string()),
                shift_rule: BusinessDayShiftRule::Before,
            },
        )
        .await
        .expect("定期B");

        // 2026年12月: 10日(木) -> 12/10、14日(月) -> 12/14
        let planned = generate_planned_incomes_for_month(&pool, 2026, 12)
            .await
            .expect("予定生成");
        assert_eq!(planned.len(), 2);

        // 入金1: 12/13(定期Bに1日差、定期Aに3日差) -> 近い定期Bにマッチするはず
        // 入金2: 12/15(定期Aに5日差 -> 境界内なので定期Aにマッチするはず)
        // 入金3: 12/25(どちらからも6日以上離れている -> 未確認に残るはず)
        let csv = "\
取引日,受入金額,払出金額,詳細1\n\
2026/12/13,152000,,フリコミ サンプルショウジ\n\
2026/12/15,98000,,フリコミ サンプルショウジ\n\
2026/12/25,50000,,フリコミ サンプルショウジ\n";

        let res = import_bank_csv(&pool, account.id, "match.csv", csv.as_bytes())
            .await
            .expect("取り込み成功");
        assert_eq!(res.matched_planned_count, 2);
        assert_eq!(res.confirmed_income_count, 2);
        assert_eq!(res.pending_deposit_count, 1);

        // 残高列がないので残高は更新されない
        assert_eq!(res.updated_balance, None);
        let acc = get_bank_account(&pool, account.id).await.expect("口座");
        assert_eq!(acc.last_balance, None);

        let monthly = list_monthly_incomes(&pool, 2026, 12)
            .await
            .expect("12月収入");
        assert_eq!(monthly.planned_total, 0);
        assert_eq!(monthly.confirmed_total, 152_000 + 98_000);

        let item_b = monthly
            .items
            .iter()
            .find(|i| i.source_name == "定期B")
            .expect("定期Bが確定していること");
        assert_eq!(item_b.status, IncomeStatus::Confirmed);
        assert_eq!(item_b.source, IncomeSource::BankCsv);
        assert_eq!(item_b.received_on, ymd(2026, 12, 13));
        assert_eq!(item_b.amount, 152_000);
        assert!(item_b.bank_transaction_id.is_some());

        let item_a = monthly
            .items
            .iter()
            .find(|i| i.source_name == "定期A")
            .expect("定期Aが確定していること");
        assert_eq!(item_a.status, IncomeStatus::Confirmed);
        assert_eq!(item_a.received_on, ymd(2026, 12, 15));
        assert_eq!(item_a.amount, 98_000);

        // 未確認は 12/25 の 1 件のみ
        let pending = list_pending_deposits(&pool, None)
            .await
            .expect("未確認一覧");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].transacted_on, ymd(2026, 12, 25));
        assert_eq!(pending[0].amount, 50_000);
    }

    #[tokio::test]
    async fn resolves_pending_deposits_and_applies_saved_deposit_rules_on_next_import() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let account = get_default_bank_account(&pool).await.expect("口座");
        let cats = income_categories(&pool).await;
        let side_income_id = cats[2].id;

        // 1回目の取り込み: 2件の未確認入金
        let csv1 = "\
取引日,受入金額,払出金額,詳細1\n\
2026/12/05,30000,,ﾌﾘｺﾐ ﾌｸｷﾞﾖｳｸﾗｲｱﾝﾄ\n\
2026/12/06,50000,,ｼﾞﾌﾞﾝｺｳｻﾞ ｲﾄﾞｳ\n";
        let res1 = import_bank_csv(&pool, account.id, "r1.csv", csv1.as_bytes())
            .await
            .expect("1回目取り込み");
        assert_eq!(res1.pending_deposit_count, 2);
        assert_eq!(count_pending_deposits(&pool).await.expect("件数"), 2);

        let pending = list_pending_deposits(&pool, None)
            .await
            .expect("未確認一覧");
        let transfer = pending
            .iter()
            .find(|p| p.amount == 50_000)
            .expect("口座移動");
        let side = pending
            .iter()
            .find(|p| p.amount == 30_000)
            .expect("副業入金");

        // ルール保存ありで「収入にする」と「収入ではない」を処理
        let created_income = resolve_deposit_as_income(
            &pool,
            ResolveDepositAsIncomeInput {
                bank_transaction_id: side.id,
                category_id: side_income_id,
                source_name: None,
                memo: Some("案件報酬".to_string()),
                save_rule: true,
            },
        )
        .await
        .expect("収入として確定");
        assert_eq!(created_income.status, IncomeStatus::Confirmed);
        assert_eq!(created_income.source, IncomeSource::BankCsv);
        assert_eq!(created_income.amount, 30_000);
        assert_eq!(created_income.category_id, side_income_id);

        resolve_deposit_as_ignored(&pool, transfer.id, true)
            .await
            .expect("収入ではないとして処理");

        assert_eq!(count_pending_deposits(&pool).await.expect("件数"), 0);

        // 2回目の取り込み: 同じ内容(表記ゆれあり)が自動で振り分けられること
        let csv2 = "\
取引日,受入金額,払出金額,詳細1\n\
2027/01/05,35000,,フリコミ フクギヨウクライアント\n\
2027/01/06,20000,,ジブンコウザ イドウ\n\
2027/01/07,1000,,未知の入金\n";
        let res2 = import_bank_csv(&pool, account.id, "r2.csv", csv2.as_bytes())
            .await
            .expect("2回目取り込み");
        assert_eq!(res2.rule_income_count, 1);
        assert_eq!(res2.rule_ignored_count, 1);
        assert_eq!(res2.confirmed_income_count, 1);
        assert_eq!(res2.pending_deposit_count, 1);

        let jan = list_monthly_incomes(&pool, 2027, 1).await.expect("1月収入");
        assert_eq!(jan.confirmed_total, 35_000);
        assert_eq!(jan.items.len(), 1);
        assert_eq!(jan.items[0].category_id, side_income_id);
    }

    #[tokio::test]
    async fn handles_duplicate_rows_without_balance_column_using_occurrence_index() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let account = get_default_bank_account(&pool).await.expect("口座");

        // 残高列なしで、同じ日に同じ内容・同じ額の入金が2件ある CSV
        let csv1 = "\
日付,入金額,出金額,摘要\n\
2026/12/10,5000,,振込テスト\n\
2026/12/10,5000,,振込テスト\n";

        let res1 = import_bank_csv(&pool, account.id, "nobal_1.csv", csv1.as_bytes())
            .await
            .expect("1回目取り込み");
        assert_eq!(res1.inserted_row_count, 2);

        // 期間が重なる別ファイル: 同じ2件 + 別の日の1件
        let csv2 = "\
日付,入金額,出金額,摘要\n\
2026/12/10,5000,,振込テスト\n\
2026/12/10,5000,,振込テスト\n\
2026/12/11,7000,,振込テスト\n";

        let res2 = import_bank_csv(&pool, account.id, "nobal_2.csv", csv2.as_bytes())
            .await
            .expect("2回目取り込み");
        assert_eq!(res2.inserted_row_count, 1);
        assert_eq!(res2.skipped_row_count, 2);
    }

    #[tokio::test]
    async fn stages_lists_commits_and_cancels_pending_bank_csv() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let account = get_default_bank_account(&pool).await.expect("口座");

        let csv1 = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/12/10,12000,,フリコミ テスト,300000\n";

        let staged = stage_bank_csv(
            &pool,
            account.id,
            "watched_bank.csv",
            csv1.as_bytes(),
            BankCsvFoundBy::Watcher,
        )
        .await
        .expect("取り込み待ち保存");
        assert_eq!(staged.preview.new_row_count, 1);
        assert_eq!(staged.preview.deposit_total, 12_000);

        let list = list_pending_bank_csv_imports(&pool)
            .await
            .expect("取り込み待ち一覧");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, staged.id);

        let committed = commit_pending_bank_csv_import(&pool, staged.id)
            .await
            .expect("本取り込み");
        assert_eq!(committed.inserted_row_count, 1);
        assert_eq!(committed.updated_balance, Some(300_000));

        // 取り込み後は一時行が消え、一覧も空になる
        let remaining_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pending_bank_csv_rows")
            .fetch_one(&pool)
            .await
            .expect("一時行カウント");
        assert_eq!(remaining_rows, 0);
        assert!(list_pending_bank_csv_imports(&pool)
            .await
            .expect("一覧")
            .is_empty());

        // 取り消しフロー
        let csv2 = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/12/15,5000,,キャンセルテスト,305000\n";
        let staged2 = stage_bank_csv(
            &pool,
            account.id,
            "cancel_bank.csv",
            csv2.as_bytes(),
            BankCsvFoundBy::Watcher,
        )
        .await
        .expect("2件目ステージ");
        cancel_pending_bank_csv_import(&pool, staged2.id)
            .await
            .expect("取り消し成功");
        assert!(list_pending_bank_csv_imports(&pool)
            .await
            .expect("一覧")
            .is_empty());
    }
}
