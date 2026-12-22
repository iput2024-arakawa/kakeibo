-- 機能3: 銀行口座・銀行CSV取り込み・定期収入・収入・入金ルール

CREATE TABLE bank_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    last_balance INTEGER,
    last_balance_on DATE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 初期データ: ゆうちょ銀行
INSERT INTO bank_accounts (name, last_balance, last_balance_on, created_at, updated_at) VALUES (
    'ゆうちょ銀行',
    NULL,
    NULL,
    strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'),
    strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')
);

CREATE TABLE bank_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_account_id INTEGER NOT NULL REFERENCES bank_accounts(id) ON DELETE RESTRICT,
    file_name TEXT NOT NULL,
    file_hash TEXT NOT NULL UNIQUE,
    row_count INTEGER NOT NULL CHECK (row_count >= 0),
    period_start DATE,
    period_end DATE,
    imported_at TEXT NOT NULL
);

CREATE INDEX idx_bank_imports_account_id ON bank_imports (bank_account_id, imported_at);

CREATE TABLE bank_transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_account_id INTEGER NOT NULL REFERENCES bank_accounts(id) ON DELETE RESTRICT,
    bank_import_id INTEGER NOT NULL REFERENCES bank_imports(id) ON DELETE RESTRICT,
    transacted_on DATE NOT NULL,
    deposit INTEGER NOT NULL DEFAULT 0 CHECK (deposit >= 0),
    withdrawal INTEGER NOT NULL DEFAULT 0 CHECK (withdrawal >= 0),
    description TEXT NOT NULL,
    description_normalized TEXT NOT NULL,
    balance INTEGER,
    row_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('DEPOSIT', 'WITHDRAWAL')),
    review_status TEXT CHECK (
        (kind = 'DEPOSIT' AND review_status IN ('PENDING', 'INCOME', 'IGNORED'))
        OR (kind = 'WITHDRAWAL' AND review_status IS NULL)
    ),
    created_at TEXT NOT NULL
);

CREATE INDEX idx_bank_transactions_account_date ON bank_transactions (bank_account_id, transacted_on);
CREATE INDEX idx_bank_transactions_review ON bank_transactions (kind, review_status, transacted_on);

CREATE TABLE recurring_incomes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    amount INTEGER NOT NULL CHECK (amount > 0),
    day_of_month INTEGER NOT NULL CHECK (day_of_month BETWEEN 1 AND 31),
    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
    match_keyword TEXT,
    shift_rule TEXT NOT NULL DEFAULT 'BEFORE' CHECK (shift_rule IN ('BEFORE', 'AFTER')),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_recurring_incomes_active ON recurring_incomes (is_active, id);

CREATE TABLE incomes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    received_on DATE NOT NULL,
    amount INTEGER NOT NULL CHECK (amount > 0),
    source_name TEXT NOT NULL,
    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK (status IN ('PLANNED', 'CONFIRMED', 'DISCARDED')),
    source TEXT NOT NULL CHECK (source IN ('MANUAL', 'RECURRING', 'BANK_CSV')),
    recurring_income_id INTEGER REFERENCES recurring_incomes(id) ON DELETE RESTRICT,
    planned_year_month TEXT,
    bank_transaction_id INTEGER UNIQUE REFERENCES bank_transactions(id) ON DELETE RESTRICT,
    memo TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    discarded_at TEXT,
    UNIQUE (recurring_income_id, planned_year_month)
);

CREATE INDEX idx_incomes_received_on ON incomes (received_on);
CREATE INDEX idx_incomes_status ON incomes (status);
CREATE INDEX idx_incomes_category_id ON incomes (category_id);
CREATE INDEX idx_incomes_recurring_id ON incomes (recurring_income_id);

CREATE TABLE deposit_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    keyword_normalized TEXT NOT NULL UNIQUE,
    action TEXT NOT NULL CHECK (action IN ('INCOME', 'IGNORE')),
    category_id INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL,
    CHECK (
        (action = 'INCOME' AND category_id IS NOT NULL)
        OR (action = 'IGNORE' AND category_id IS NULL)
    )
);
