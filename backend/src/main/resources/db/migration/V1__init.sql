CREATE TABLE cards (
    id                   TEXT PRIMARY KEY,
    name                 TEXT    NOT NULL,
    issuer               TEXT    NOT NULL,
    closing_day          INTEGER NOT NULL CHECK (closing_day BETWEEN 1 AND 31 OR closing_day = 99),
    payment_day          INTEGER NOT NULL CHECK (payment_day BETWEEN 1 AND 31),
    payment_month_offset INTEGER NOT NULL CHECK (payment_month_offset BETWEEN 0 AND 3),
    last4                TEXT,
    created_at           TEXT    NOT NULL,
    updated_at           TEXT    NOT NULL
);

CREATE TABLE categories (
    id                      TEXT PRIMARY KEY,
    name                    TEXT    NOT NULL UNIQUE,
    is_small_payment_target INTEGER NOT NULL DEFAULT 0,
    sort_order              INTEGER NOT NULL,
    created_at              TEXT    NOT NULL,
    updated_at              TEXT    NOT NULL
);

CREATE TABLE shop_category_rules (
    id          TEXT PRIMARY KEY,
    pattern     TEXT    NOT NULL,
    category_id TEXT    NOT NULL REFERENCES categories (id),
    priority    INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);

CREATE TABLE csv_imports (
    id          TEXT PRIMARY KEY,
    card_id     TEXT REFERENCES cards (id),
    file_name   TEXT    NOT NULL,
    file_hash   TEXT    NOT NULL UNIQUE,
    row_count   INTEGER NOT NULL,
    status      TEXT    NOT NULL,
    imported_at TEXT,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);

-- 仮登録中の行。取り込みか取り消しで削除する(CSVファイル自体は保存しない)
CREATE TABLE csv_import_rows (
    id            TEXT PRIMARY KEY,
    csv_import_id TEXT    NOT NULL REFERENCES csv_imports (id) ON DELETE CASCADE,
    line_no       INTEGER NOT NULL,
    used_on       TEXT,
    amount        INTEGER,
    shop_raw      TEXT,
    error         TEXT,
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL
);

CREATE TABLE email_messages (
    id               TEXT PRIMARY KEY,
    gmail_message_id TEXT NOT NULL UNIQUE,
    card_id          TEXT REFERENCES cards (id),
    received_at      TEXT NOT NULL,
    parse_result     TEXT NOT NULL,
    subject          TEXT,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);

CREATE TABLE transactions (
    id               TEXT PRIMARY KEY,
    card_id          TEXT REFERENCES cards (id),
    used_on          TEXT    NOT NULL,
    used_at          TEXT,
    amount           INTEGER NOT NULL CHECK (amount > 0),
    shop_raw         TEXT    NOT NULL,
    shop_normalized  TEXT    NOT NULL,
    category_id      TEXT REFERENCES categories (id),
    source           TEXT    NOT NULL,
    status           TEXT    NOT NULL,
    matched_batch_id TEXT,
    email_message_id TEXT REFERENCES email_messages (id),
    csv_import_id    TEXT REFERENCES csv_imports (id),
    discarded_at     TEXT,
    created_at       TEXT    NOT NULL,
    updated_at       TEXT    NOT NULL
);
CREATE INDEX idx_transactions_used_on ON transactions (used_on);
CREATE INDEX idx_transactions_card ON transactions (card_id, used_on);

CREATE TABLE alerts (
    id             TEXT PRIMARY KEY,
    transaction_id TEXT REFERENCES transactions (id) ON DELETE CASCADE,
    type           TEXT NOT NULL,
    severity       TEXT NOT NULL,
    detail         TEXT,
    read_at        TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

CREATE TABLE app_settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

INSERT INTO app_settings (key, value, updated_at) VALUES
    ('small_payment_threshold', '1000', '2026-01-01T00:00:00.000Z'),
    ('watch_folder', '~/Downloads', '2026-01-01T00:00:00.000Z');

INSERT INTO categories (id, name, is_small_payment_target, sort_order, created_at, updated_at) VALUES
    ('cat-food',        '食費',           0, 1,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-convenience', 'コンビニ',       1, 2,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-drugstore',   '薬局',           1, 3,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-cafe',        'カフェ',         0, 4,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-fastfood',    'ファストフード', 0, 5,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-vending',     '自販機',         0, 6,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-daily',       '日用品',         0, 7,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-transport',   '交通',           0, 8,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-online',      '通販',           0, 9,  '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-sub',         'サブスク',       0, 10, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-fun',         '娯楽',           0, 11, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('cat-other',       'その他',         0, 12, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z');

-- pattern は正規化後の形(NFKC・大文字・空白なし)で持つ
INSERT INTO shop_category_rules (id, pattern, category_id, priority, created_at, updated_at) VALUES
    ('rule-01', 'セブンイレブン',   'cat-convenience', 0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-02', 'ファミリーマート', 'cat-convenience', 0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-03', 'ローソン',         'cat-convenience', 0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-04', 'マツモトキヨシ',   'cat-drugstore',   0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-05', 'ウエルシア',       'cat-drugstore',   0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-06', 'スギ薬局',         'cat-drugstore',   0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-07', 'スターバックス',   'cat-cafe',        0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-08', 'ドトール',         'cat-cafe',        0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-09', 'マクドナルド',     'cat-fastfood',    0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
    ('rule-10', 'AMAZON',           'cat-online',      0, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z');
