//! Waritsuke の Qt の層。
//!
//! - `TypesetView`（QML の項目、`import Waritsuke`）：テスト用の記法の原稿を組んで一ページを描く。
//! - `cpp/paint.h` の `waritsuke::paint_glyphs`：字形の列を QPainter で描く。Widgets からも使える。

pub mod paint;
pub mod view;
