-- 機能5: Gmail 利用通知メールの取り込み・同期状態

CREATE TABLE email_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    gmail_message_id TEXT NOT NULL UNIQUE,
    issuer TEXT CHECK (
        issuer IS NULL OR issuer IN ('RAKUTEN', 'AMAZON_MASTERCARD', 'JCB', 'PAIDY', 'ORICO', 'OTHER')
    ),
    from_address TEXT NOT NULL,
    subject TEXT NOT NULL,
    received_at TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('IMPORTED', 'IGNORED', 'FAILED', 'NO_CARD')),
    failure_reason TEXT,
    transaction_count INTEGER NOT NULL DEFAULT 0 CHECK (transaction_count >= 0),
    created_at TEXT NOT NULL
);

CREATE INDEX idx_email_messages_status_received ON email_messages (status, received_at DESC, id DESC);

-- 明細へのメール紐付けと利用日時(再送メールの二重取り込み防止用)
ALTER TABLE transactions ADD COLUMN email_message_id INTEGER REFERENCES email_messages(id) ON DELETE RESTRICT;
ALTER TABLE transactions ADD COLUMN used_at TEXT;

CREATE INDEX idx_transactions_email_message_id ON transactions (email_message_id);
CREATE INDEX idx_transactions_card_used_at_amount ON transactions (card_id, used_at, amount);

-- Gmail 同期状態(常に1行)
CREATE TABLE email_sync_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    last_synced_at TEXT,
    sync_start_on DATE,
    last_error TEXT,
    last_imported_count INTEGER NOT NULL DEFAULT 0 CHECK (last_imported_count >= 0),
    last_ignored_count INTEGER NOT NULL DEFAULT 0 CHECK (last_ignored_count >= 0),
    last_failed_count INTEGER NOT NULL DEFAULT 0 CHECK (last_failed_count >= 0),
    last_no_card_count INTEGER NOT NULL DEFAULT 0 CHECK (last_no_card_count >= 0),
    last_transaction_count INTEGER NOT NULL DEFAULT 0 CHECK (last_transaction_count >= 0)
);

INSERT INTO email_sync_state (id) VALUES (1);
