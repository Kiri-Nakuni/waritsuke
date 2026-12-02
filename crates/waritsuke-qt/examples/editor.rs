//! テスト用のエディタ（左に原稿、右にプレビュー）。使い方：`cargo run -p waritsuke-qt --example editor -- [原稿]`
//!
//! 原稿を書くと、待ち時間（0.3 秒）の後に組み直す。カーソルのある段落は貪欲法で組む。

fn main() {
    let path = std::env::args().nth(1).unwrap_or_default();
    std::process::exit(waritsuke_qt::editor::run(&path));
}
