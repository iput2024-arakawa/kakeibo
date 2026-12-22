//! 家計簿アプリの業務ロジックとデータベース層。
//!
//! Tauri に依存せず、`cargo test` 単体で検証できる構成にする。

pub mod billing;
pub mod card;
pub mod category;
pub mod db;
pub mod error;
pub mod expense;
pub mod holiday;
pub mod loan;
pub mod payment;
pub mod shop_name;
pub mod time;

pub use error::{KakeiboError, Result};
