//! テスト用のエディタ：左に原稿（テスト用の記法）、右にプレビュー（Widgets の項目 `TypesetWidget`）。
//! 原稿を書くと、待ち時間の後に組み直す。カーソルのある段落は貪欲法で組む（プレビューのモード）。

#[cxx::bridge(namespace = "waritsuke")]
mod ffi {
    unsafe extern "C++" {
        include!("waritsuke-qt/cpp/editor.h");

        /// エディタを開き、閉じるまで待つ。`path` が空でなければ、その原稿を開く。戻り値は終了の状態。
        fn run_editor(path: &str) -> i32;
    }
}

/// エディタを開き、閉じるまで待つ（`QApplication` を作るので、ほかに Qt のアプリケーションがないときに呼ぶ）。
pub fn run(path: &str) -> i32 {
    ffi::run_editor(path)
}
