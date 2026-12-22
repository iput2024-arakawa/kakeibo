-- 機能2: カード・ローンと分割払いテーブル、明細へのカード紐付け

CREATE TABLE cards (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    issuer TEXT NOT NULL CHECK (
        issuer IN ('RAKUTEN', 'AMAZON_MASTERCARD', 'JCB', 'PAIDY', 'ORICO', 'OTHER')
    ),
    kind TEXT NOT NULL CHECK (kind IN ('CREDIT', 'BNPL', 'LOAN')),
    closing_day INTEGER NOT NULL CHECK (closing_day BETWEEN 1 AND 31),
    payment_day INTEGER NOT NULL CHECK (payment_day BETWEEN 1 AND 31),
    payment_month_offset INTEGER NOT NULL CHECK (payment_month_offset IN (1, 2)),
    last4 TEXT CHECK (
        last4 IS NULL OR (length(last4) = 4 AND last4 NOT GLOB '*[^0-9]*')
    ),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    planned_cancel INTEGER NOT NULL DEFAULT 0 CHECK (planned_cancel IN (0, 1)),
    memo TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_cards_active ON cards (is_active, id);

ALTER TABLE transactions ADD COLUMN card_id INTEGER REFERENCES cards(id) ON DELETE RESTRICT;

CREATE INDEX idx_transactions_card_id ON transactions (card_id);

CREATE TABLE loans (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    card_id INTEGER REFERENCES cards(id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('LOAN', 'INSTALLMENT')),
    total_amount INTEGER NOT NULL CHECK (total_amount > 0),
    monthly_amount INTEGER NOT NULL CHECK (monthly_amount > 0),
    first_payment_on DATE NOT NULL,
    payment_count INTEGER NOT NULL CHECK (payment_count >= 1),
    payment_day INTEGER NOT NULL CHECK (payment_day BETWEEN 1 AND 31),
    count_as_expense INTEGER NOT NULL CHECK (count_as_expense IN (0, 1)),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    memo TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_loans_card_id ON loans (card_id);
CREATE INDEX idx_loans_active ON loans (is_active, id);
