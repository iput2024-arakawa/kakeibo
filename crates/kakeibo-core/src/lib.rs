//! 家計簿アプリの業務ロジックとデータベース層。
//!
//! Tauri に依存せず、`cargo test` 単体で検証できる構成にする。

pub mod alert;
pub mod analytics;
pub mod annual;
pub mod backup;
pub mod bank_csv;
pub mod bank_import;
pub mod billing;
pub mod budget;
pub mod card;
pub mod card_csv;
pub mod card_import;
pub mod category;
pub mod category_rule;
pub mod db;
pub mod email_import;
pub mod email_parse;
pub mod error;
pub mod expense;
pub mod export;
pub mod forecast;
pub mod holiday;
pub mod income;
pub mod loan;
pub mod matching;
pub mod payment;
pub mod recurring;
pub mod shop_name;
pub mod time;
pub mod watch;
pub mod withdrawal_check;

pub use error::{KakeiboError, Result};
