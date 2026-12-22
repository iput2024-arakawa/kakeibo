//! 家計簿アプリの業務ロジックとデータベース層。
//!
//! Tauri に依存せず、`cargo test` 単体で検証できる構成にする。

pub mod db;
pub mod error;

pub use error::{KakeiboError, Result};
