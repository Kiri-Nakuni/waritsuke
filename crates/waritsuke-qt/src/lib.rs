//! Waritsuke の Qt の層。
//!
//! - `TypesetView`（QML の項目、`import Waritsuke`）：テスト用の記法の原稿を組んで一ページを描く。
//! - `TypesetDocument`（表示を持たない QObject）と `cpp/widget.h` の `waritsuke::TypesetWidget`（Widgets の
//!   項目）：同じことを Widgets で行う。
//! - `cpp/paint.h` の `waritsuke::paint_runs`：字形の並びを QPainter で描く。
//! - `select`：プレビューの文字の選択（位置から字形を引き、選んだ範囲の文字列を作る）。
//! - `editor::run`：原稿を書きながら確かめる、テスト用のエディタ（左に原稿、右にプレビュー）。

// 描画の領域の値（大きさ・倍率）を個々の引数で受ける（QML・C++ から呼ぶ）ので、引数が多い。
#[allow(clippy::too_many_arguments)]
pub mod document;
pub mod editor;
pub mod paint;
pub mod preview;
pub mod select;
pub mod sfnt;
pub mod view;
