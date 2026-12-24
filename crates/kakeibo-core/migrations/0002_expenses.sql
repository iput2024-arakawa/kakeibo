-- 機能1: カテゴリと支出明細テーブル

CREATE TABLE categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('EXPENSE', 'INCOME')),
    color TEXT NOT NULL CHECK (length(color) = 7 AND substr(color, 1, 1) = '#'),
    sort_order INTEGER NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_categories_kind_sort ON categories (kind, sort_order, id);

CREATE TABLE transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    used_on DATE NOT NULL,
    amount INTEGER NOT NULL CHECK (amount > 0),
    shop_name TEXT NOT NULL,
    shop_name_normalized TEXT NOT NULL,
    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
    payment_method TEXT NOT NULL CHECK (payment_method IN ('CASH', 'CARD')),
    source TEXT NOT NULL CHECK (source IN ('MANUAL', 'EMAIL', 'CSV')),
    status TEXT NOT NULL CHECK (status IN ('PROVISIONAL', 'CONFIRMED', 'NEEDS_REVIEW', 'DISCARDED')),
    memo TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    discarded_at TEXT
);

CREATE INDEX idx_transactions_used_on ON transactions (used_on);
CREATE INDEX idx_transactions_status ON transactions (status);
CREATE INDEX idx_transactions_category_id ON transactions (category_id);

-- 初期カテゴリ(支出)
INSERT INTO categories (name, kind, color, sort_order, is_active, created_at, updated_at) VALUES
    ('食費', 'EXPENSE', '#4f8a5b', 1, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('外食', 'EXPENSE', '#c97b3a', 2, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('日用品', 'EXPENSE', '#4e8b9c', 3, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('ガス・光熱水費', 'EXPENSE', '#c79a2e', 4, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('通信費', 'EXPENSE', '#4a73a8', 5, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('交通費', 'EXPENSE', '#3f8c7d', 6, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('住居', 'EXPENSE', '#7a6855', 7, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('医療・薬', 'EXPENSE', '#c25d6b', 8, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('趣味・娯楽', 'EXPENSE', '#8364a8', 9, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('衣服・美容', 'EXPENSE', '#b86b99', 10, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('教育・書籍', 'EXPENSE', '#556b9c', 11, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('サブスク', 'EXPENSE', '#3f7a8c', 12, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('交際費', 'EXPENSE', '#c46d4e', 13, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('ローン返済', 'EXPENSE', '#9e4f4f', 14, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('その他', 'EXPENSE', '#7a8280', 15, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'));

-- 初期カテゴリ(収入)
INSERT INTO categories (name, kind, color, sort_order, is_active, created_at, updated_at) VALUES
    ('給料', 'INCOME', '#2e7d5b', 1, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('賞与', 'INCOME', '#3d7ea6', 2, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('副収入', 'INCOME', '#6e8c45', 3, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')),
    ('その他収入', 'INCOME', '#6f7a85', 4, 1, strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'), strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'));
