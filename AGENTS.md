# 作業のルール(コーディングエージェント向け)

このリポジトリは個人用の家計簿デスクトップアプリです。作業を始める前に、この文書と `docs/design.md` を読んでください。

## 構成

- Tauri 2 のデスクトップアプリ。画面は React + TypeScript + Vite + Recharts、裏側は Rust。
- Cargo のワークスペースにする。
  - `crates/kakeibo-core`: 業務ロジックとDB(Tauri に依存しない)。解析・突き合わせ・支払日の計算・集計・保存はすべてここに置き、`cargo test` で確かめる。
  - `src-tauri`: Tauri の command は薄くし、`kakeibo-core` を呼ぶだけにする。
- DB は SQLite。`sqlx`(runtime は tokio、ランタイムで検査するクエリ `sqlx::query` / `query_as`)を使い、スキーマは `crates/kakeibo-core/migrations/` の連番マイグレーションで管理する。一度コミットしたマイグレーションは書き換えず、新しいファイルを足す。
- 旧実装(Java / Spring Boot + React + Electron)は `legacy/` にある。仕様の参考にしてよいが、コードはそこから import・ビルドしない。`legacy/` は変更しない。

## コードの決まり

- 金額は円の整数(`i64`)。浮動小数点で金額を扱わない。
- 日付は `chrono::NaiveDate`、日時は `chrono::DateTime<FixedOffset>`(日本時間 +09:00)。
- Rust のライブラリコードでは `unwrap()` / `expect()` / `panic!` を使わない(テストでは可)。エラーは `thiserror` で型を作り、command では画面に出せる日本語のメッセージに変える。
- SQL に値を埋め込むときは必ずバインド(`?`)を使い、文字列連結しない。
- コメント・画面の文言・エラーメッセージは日本語。識別子は英語。
- 新しいロジックには必ずテストを書く。DBを使うテストは `sqlite::memory:` で行う。
- 画面から呼べる Tauri の機能(capabilities)は必要なものだけにする。CSP は外部の読み込みを許さない。
- 依存を足すときは、広く使われ保守されているものを選ぶ。

## 個人情報と安全

- 本物の明細・メール・口座情報をリポジトリに入れない。テストデータは架空のものだけ。`.gitignore` の除外を外さない。
- パスワード・トークン・鍵はDBやファイルに平文で保存しない(macOS のキーチェーン、`keyring` クレートを使う)。
- ログに金額・店名・メール本文などの明細の中身を出さない。

## 作業の範囲

- リポジトリの外のファイルや、PC・シェルの設定を変更しない。`sudo` を使わない。
- グローバルなインストール(`npm -g`、`cargo install`、`brew install` など)をしない。必要な道具はプロジェクトの依存(npm の devDependencies など)として入れる。どうしても必要なら、作業を止めてその旨を最後の報告に書く。
- git の commit・push・ブランチ操作はしない(レビュー側が行う)。
- 作業の最後に、次をすべて通してから終える。
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `npm run build`(型チェックを含む)
- 最後の報告には、作ったもの・変えたファイル・設計上の判断・未確認のことを日本語で書く。
