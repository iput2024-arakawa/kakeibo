// リリースビルド時の Windows で余分なコンソールウィンドウを出さない
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = kakeibo_lib::run() {
        eprintln!("家計簿アプリの起動に失敗しました: {err}");
        std::process::exit(1);
    }
}
