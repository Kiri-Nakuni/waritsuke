//! Waritsuke の Qt の層。
//!
//! - `TypesetView`（QML の項目、`import Waritsuke`）：テスト用の記法の原稿を組んで一ページを描く。
//! - `cpp/paint.h` の `waritsuke::paint_runs`：字形の並びを QPainter で描く。Widgets からも使える。

pub mod paint;
pub mod sfnt;
pub mod view;
