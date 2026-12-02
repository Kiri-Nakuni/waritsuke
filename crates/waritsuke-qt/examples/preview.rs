//! テスト用の記法の原稿を表示する。使い方：`cargo run -p waritsuke-qt --example preview -- <原稿>`
//! 左右の矢印でページを送る（縦組の順に、左が次のページ）。

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

// QML の型（TypesetView）を登録するために、ライブラリをリンクする。
use waritsuke_qt as _;

fn main() {
    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/Waritsuke/qml/main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
