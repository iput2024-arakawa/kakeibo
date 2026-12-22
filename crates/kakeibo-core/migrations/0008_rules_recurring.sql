-- 機能8: 店名→カテゴリ学習ルール、固定費マーク、通知種別 RECURRING_NEW 追加

CREATE TABLE shop_category_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    pattern_normalized TEXT NOT NULL,
    match_type TEXT NOT NULL CHECK (match_type IN ('EXACT', 'CONTAINS')),
    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
    source TEXT NOT NULL CHECK (source IN ('PRESET', 'LEARNED', 'MANUAL')),
    hit_count INTEGER NOT NULL DEFAULT 0 CHECK (hit_count >= 0),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (pattern_normalized, match_type)
);

CREATE INDEX idx_shop_category_rules_match_type
    ON shop_category_rules (match_type, source);
CREATE INDEX idx_shop_category_rules_category_id
    ON shop_category_rules (category_id);

-- 初期データ(source = PRESET, match_type = CONTAINS, 正規化済み)
-- 利用者が設定画面から編集・削除できる
WITH preset_entries(pattern, category_name) AS (
    VALUES
        -- 交通費
        ('jr', '交通費'),
        ('suica', '交通費'),
        ('pasmo', '交通費'),
        ('メトロ', '交通費'),
        ('東急', '交通費'),
        ('小田急', '交通費'),
        ('京王', '交通費'),
        ('西武', '交通費'),
        ('東武', '交通費'),
        ('タクシー', '交通費'),
        -- ガス・光熱水費
        ('電力', 'ガス・光熱水費'),
        ('ガス', 'ガス・光熱水費'),
        ('水道', 'ガス・光熱水費'),
        -- 通信費
        ('ドコモ', '通信費'),
        ('docomo', '通信費'),
        ('au', '通信費'),
        ('ソフトバンク', '通信費'),
        ('softbank', '通信費'),
        ('楽天モバイル', '通信費'),
        ('ahamo', '通信費'),
        ('povo', '通信費'),
        ('uq', '通信費'),
        -- サブスク
        ('netflix', 'サブスク'),
        ('spotify', 'サブスク'),
        ('youtube', 'サブスク'),
        ('amazon prime', 'サブスク'),
        ('apple.com/bill', 'サブスク'),
        ('disney', 'サブスク'),
        ('u-next', 'サブスク'),
        -- 外食
        ('マクドナルド', '外食'),
        ('スターバックス', '外食'),
        ('すき家', '外食'),
        ('吉野家', '外食'),
        ('松屋', '外食'),
        ('ガスト', '外食'),
        ('サイゼリヤ', '外食'),
        -- 医療・薬
        ('薬局', '医療・薬'),
        ('ドラッグ', '医療・薬'),
        ('クリニック', '医療・薬'),
        ('病院', '医療・薬'),
        -- 日用品
        ('ダイソー', '日用品'),
        ('セリア', '日用品'),
        ('ニトリ', '日用品'),
        -- 食費
        ('スーパー', '食費'),
        ('イオン', '食費'),
        ('西友', '食費'),
        ('ライフ', '食費')
)
INSERT INTO shop_category_rules (
    pattern_normalized,
    match_type,
    category_id,
    source,
    hit_count,
    created_at,
    updated_at
)
SELECT
    p.pattern,
    'CONTAINS',
    c.id,
    'PRESET',
    0,
    strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours'),
    strftime('%Y-%m-%dT%H:%M:%S+09:00', 'now', '+9 hours')
FROM preset_entries p
INNER JOIN categories c
    ON c.kind = 'EXPENSE' AND c.name = p.category_name;

-- 固定費・サブスクに対する利用者のマーク(必要 / 解約予定 / 固定費ではない)とメモ
CREATE TABLE recurring_marks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    shop_key TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL CHECK (status IN ('KEEP', 'CANCEL_PLANNED', 'IGNORE')),
    memo TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_recurring_marks_status ON recurring_marks (status);

-- 通知テーブルに RECURRING_NEW を追加するため CHECK 制約を再作成する
CREATE TABLE alerts_new (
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
            'LOAN_COMPLETED',
            'RECURRING_NEW'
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

INSERT INTO alerts_new (
    id, kind, severity, title, message, dedupe_key,
    related_transaction_id, related_card_id, related_loan_id,
    created_at, read_at, resolved_at, notified_at
)
SELECT
    id, kind, severity, title, message, dedupe_key,
    related_transaction_id, related_card_id, related_loan_id,
    created_at, read_at, resolved_at, notified_at
FROM alerts;

DROP TABLE alerts;
ALTER TABLE alerts_new RENAME TO alerts;

CREATE INDEX idx_alerts_status_created
    ON alerts (resolved_at, read_at, created_at DESC, id DESC);
CREATE INDEX idx_alerts_kind_related_tx
    ON alerts (kind, related_transaction_id);
CREATE INDEX idx_alerts_notified
    ON alerts (notified_at);
