//! Waritsuke の組版の本体。
//!
//! 構造化された文書（[`Document`]）を受け取り、JLReq に従って縦組・横組で組む。
//! Qt にも原稿の記法にも依存せず、入出力もしない。

#![forbid(unsafe_code)]

mod doc;
mod font;
mod length;
mod settings;

pub use doc::{Block, Document, Inline, InlineKind, Paragraph, Ruby, RubyPair, SourceSpan};
pub use font::{FontData, FontId};
pub use length::{Length, Scaled, Sp};
pub use settings::{Direction, FontSet, Lang, LineSpacing, PageMode, PageSpec, PaperSize, Settings};
