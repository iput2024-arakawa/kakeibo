-- 機能7: 予算・引き落とし確認キーワード・通知テーブル

CREATE TABLE budgets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    category_id INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    monthly_limit INTEGER NOT NULL CHECK (monthly_limit > 0),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- category_id は一意。NULL(支出全体)の行も 1 つだけにする
CREATE UNIQUE INDEX idx_budgets_category_unique
    ON budgets (COALESCE(category_id, -1));

-- ゆうちょの出金内容に含まれるカードごとの引き落とし文字(NULL 可、利用者が編集可能)
ALTER TABLE cards ADD COLUMN bank_withdrawal_keyword TEXT;

-- 既存カードに対してカード会社ごとの初期値候補(未確認)を補完する
UPDATE cards
SET bank_withdrawal_keyword = CASE issuer
    WHEN 'RAKUTEN' THEN 'ラクテンカ-ド'
    WHEN 'AMAZON_MASTERCARD' THEN 'ミツイスミトモカ-ド'
    WHEN 'JCB' THEN 'ジエ-シ-ビ-'
    WHEN 'PAIDY' THEN 'ペイデイ'
    WHEN 'ORICO' THEN 'オリコ'
    ELSE NULL
END
WHERE bank_withdrawal_keyword IS NULL;

CREATE TABLE alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK (
        kind IN (
            'CSV_ONLY',
            'EMAIL_ONLY',
            'BUDGET_80',
            'BUDGET_100',
            'BALANCE_SHORTAGE',
            'BALANCE_STALE',
            'PAYMENT_UPCOMING',
            'WITHDRAWAL_MISMATCH',
            'WITHDRAWAL_MISSING',
            'PAYMENTS_FINISHED',
            'LOAN_COMPLETED'
        )
    ),
    severity TEXT NOT NULL CHECK (severity IN ('INFO', 'WARNING', 'CRITICAL')),
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    dedupe_key TEXT NOT NULL UNIQUE,
    related_transaction_id INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
    related_card_id INTEGER REFERENCES cards(id) ON DELETE SET NULL,
    related_loan_id INTEGER REFERENCES loans(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    read_at TEXT,
    resolved_at TEXT,
    notified_at TEXT
);

CREATE INDEX idx_alerts_status_created
    ON alerts (resolved_at, read_at, created_at DESC, id DESC);
CREATE INDEX idx_alerts_kind_related_tx
    ON alerts (kind, related_transaction_id);
CREATE INDEX idx_alerts_notified
    ON alerts (notified_at);
