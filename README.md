# 家計簿

「生活の無駄な支払いを減らす」ための個人用デスクトップ家計簿アプリです。  
Tauri 2 + Rust + SQLite をバックエンドに、React + TypeScript + Vite を画面に使っています。

※ 旧実装(Java / Spring Boot + React + Electron)は `legacy/` に残しています。

## 必要なもの

- Rust (Cargo / rustfmt / clippy を含むツールチェーン)
- Node.js (npm を含む)

## 開発時の起動方法

依存パッケージをインストールしてから、Tauri の開発モードを起動します。

```bash
npm install
npm run tauri dev
```

`@tauri-apps/cli` はプロジェクトの `devDependencies` に含まれているため、グローバルインストールは不要です。

## テストと検証

```bash
# フォーマット確認
cargo fmt --all -- --check

# 静的解析
cargo clippy --workspace --all-targets -- -D warnings

# Rust テスト (インメモリ SQLite を使用)
cargo test --workspace

# フロントエンドの型チェックとビルド
npm run build
```

## ディレクトリ構成

- `crates/kakeibo-core/`: 業務ロジック・SQLite 接続・マイグレーション(Tauri 非依存)
- `src-tauri/`: Tauri 2 アプリ本体と薄いコマンド層
- `src/`: React + TypeScript による画面と Tauri API ラッパー(`src/api/`)
- `docs/design.md`: 設計と機能計画
- `legacy/`: 旧実装(参照専用)
