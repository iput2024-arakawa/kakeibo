//! 家計簿コアの共通エラー型。

use thiserror::Error;

/// 家計簿コアの処理で発生するエラー。
#[derive(Debug, Error)]
pub enum KakeiboError {
    /// データベース操作で発生したエラー。
    #[error("データベースエラー: {0}")]
    Database(#[from] sqlx::Error),

    /// マイグレーション適用時に発生したエラー。
    #[error("マイグレーションエラー: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    /// ファイルやディレクトリの入出力エラー。
    #[error("入出力エラー: {0}")]
    Io(#[from] std::io::Error),

    /// 入力値や設定値が不正な場合のエラー。
    #[error("入力エラー: {0}")]
    Validation(String),

    /// 対象のデータが見つからない場合のエラー。
    #[error("データ未検出: {0}")]
    NotFound(String),

    /// 重複や状態不整合により操作できない場合のエラー。
    #[error("競合エラー: {0}")]
    Conflict(String),

    /// データベースに保存された値の形式が想定外だった場合のエラー。
    #[error("データ不整合: {0}")]
    DataIntegrity(String),
}

/// 家計簿コア共通の Result 型。
pub type Result<T> = std::result::Result<T, KakeiboError>;

impl KakeiboError {
    /// 画面表示用の日本語エラーメッセージを返す。
    ///
    /// 内部の詳細や明細の内容を含めず、利用者が状況を把握できる文言にする。
    pub fn user_message(&self) -> String {
        match self {
            Self::Database(_) => "データベースの読み書きに失敗しました。".to_string(),
            Self::Migration(_) => {
                "データベースの更新(マイグレーション)に失敗しました。".to_string()
            }
            Self::Io(_) => "ファイルまたはフォルダの操作に失敗しました。".to_string(),
            Self::Validation(message) | Self::NotFound(message) | Self::Conflict(message) => {
                message.clone()
            }
            Self::DataIntegrity(_) => "保存されたデータの形式を読み取れませんでした。".to_string(),
        }
    }
}
