-- 機能4: カード明細CSVの取り込み・フォルダ監視・突き合わせ・要確認理由

-- カードごとに利用通知メールを取り込み始めた日(NULL ならメール追跡なし)
ALTER TABLE cards ADD COLUMN email_tracking_since DATE;

-- カード明細CSVの取り込み履歴・取り込み待ち
CREATE TABLE card_csv_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id INTEGER REFERENCES cards(id) ON DELETE RESTRICT,
    file_name TEXT NOT NULL,
    file_hash TEXT NOT NULL UNIQUE,
    issuer TEXT NOT NULL CHECK (
        issuer IN ('RAKUTEN', 'AMAZON_MASTERCARD', 'JCB', 'PAIDY', 'ORICO', 'OTHER')
    ),
    row_count INTEGER NOT NULL CHECK (row_count >= 0),
    skipped_row_count INTEGER NOT NULL DEFAULT 0 CHECK (skipped_row_count >= 0),
    non_positive_row_count INTEGER NOT NULL DEFAULT 0 CHECK (non_positive_row_count >= 0),
    period_start DATE,
    period_end DATE,
    status TEXT NOT NULL CHECK (status IN ('PENDING', 'IMPORTED', 'CANCELLED')),
    found_by TEXT NOT NULL CHECK (found_by IN ('MANUAL', 'WATCHER')),
    created_at TEXT NOT NULL,
    imported_at TEXT
);

CREATE INDEX idx_card_csv_imports_status ON card_csv_imports (status, created_at);

-- 取り込み待ちのカードCSV行(取り込みまたは取り消しで削除する)
CREATE TABLE card_csv_import_rows (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    import_id INTEGER NOT NULL REFERENCES card_csv_imports(id) ON DELETE CASCADE,
    used_on DATE NOT NULL,
    amount INTEGER NOT NULL CHECK (amount > 0),
    shop_name TEXT NOT NULL,
    raw_line_no INTEGER NOT NULL CHECK (raw_line_no >= 1)
);

CREATE INDEX idx_card_csv_import_rows_import_id ON card_csv_import_rows (import_id, id);

-- 明細へのカードCSV紐付けと要確認の理由
ALTER TABLE transactions ADD COLUMN card_csv_import_id INTEGER REFERENCES card_csv_imports(id) ON DELETE RESTRICT;
ALTER TABLE transactions ADD COLUMN review_reason TEXT CHECK (
    review_reason IS NULL OR review_reason IN ('CSV_ONLY', 'EMAIL_ONLY')
);

CREATE INDEX idx_transactions_card_csv_import_id ON transactions (card_csv_import_id);
CREATE INDEX idx_transactions_review_reason ON transactions (status, review_reason, used_on);

-- フォルダ監視で処理済みのファイルハッシュと結果(起動時スキャンでの二重処理防止)
CREATE TABLE watched_files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_hash TEXT NOT NULL UNIQUE,
    file_name TEXT NOT NULL,
    result TEXT NOT NULL CHECK (
        result IN ('CARD_STAGED', 'BANK_STAGED', 'UNSUPPORTED', 'DUPLICATE', 'ERROR')
    ),
    created_at TEXT NOT NULL
);

-- フォルダ監視などで検出した銀行CSVの取り込み待ち
CREATE TABLE pending_bank_csv_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_account_id INTEGER NOT NULL REFERENCES bank_accounts(id) ON DELETE RESTRICT,
    file_name TEXT NOT NULL,
    file_hash TEXT NOT NULL UNIQUE,
    has_balance_column INTEGER NOT NULL CHECK (has_balance_column IN (0, 1)),
    status TEXT NOT NULL CHECK (status IN ('PENDING', 'IMPORTED', 'CANCELLED')),
    found_by TEXT NOT NULL CHECK (found_by IN ('MANUAL', 'WATCHER')),
    created_at TEXT NOT NULL,
    imported_at TEXT
);

CREATE INDEX idx_pending_bank_csv_imports_status ON pending_bank_csv_imports (status, created_at);

-- 取り込み待ちの銀行CSV行(取り込みまたは取り消しで削除する)
CREATE TABLE pending_bank_csv_rows (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    pending_import_id INTEGER NOT NULL REFERENCES pending_bank_csv_imports(id) ON DELETE CASCADE,
    transacted_on DATE NOT NULL,
    deposit INTEGER NOT NULL DEFAULT 0 CHECK (deposit >= 0),
    withdrawal INTEGER NOT NULL DEFAULT 0 CHECK (withdrawal >= 0),
    description TEXT NOT NULL,
    balance INTEGER
);

CREATE INDEX idx_pending_bank_csv_rows_import_id ON pending_bank_csv_rows (pending_import_id, id);
