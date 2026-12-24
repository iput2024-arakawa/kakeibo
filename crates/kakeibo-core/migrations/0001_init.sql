-- 初期スキーマ: アプリ設定を保持するテーブル
CREATE TABLE app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
