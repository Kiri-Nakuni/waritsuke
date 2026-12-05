//! Waritsuke の組版の本体。
//!
//! 構造化された文書（[`Document`]）を受け取り、JLReq に従って縦組・横組で組む。
//! Qt にも原稿の記法にも依存せず、入出力もしない。

#![forbid(unsafe_code)]

mod decor;
mod display;
mod doc;
mod engine;
mod font;
mod jlreq;
mod length;
mod line;
mod notes;
mod page;
mod para;
mod parallel;
mod ruby;
mod settings;
mod shape;
mod stack;
#[cfg(test)]
mod tests;

pub use decor::{Canvas, Decorate, PageInfo, Text, TextStyle};
pub use display::{
    Diagnostic, DiagnosticKind, DisplayItem, Folio, GlyphRun, Layout, LayoutDiff, Page, PagePlace, PageSide,
    PlacedObject, PositionedGlyph, Rect, Region, Rotation, Rule, RunRole,
};
pub use doc::{
    Align, Anchor, Block, BlockObject, Document, Edge, Heading, HeadingForm, HeadingPunctuation, HeadingSpan, Inline,
    InlineKind, InlineObject, InlineStyle, Layer, Note, NoteKind, Object, ObjectWrap, Overlay, PageBreak, Paragraph,
    ParagraphStyle, Placement, Plane, Quote, Ruby, RubyKind, RubyPair, RubyPosition, ScriptColumn, Scripts, Side,
    SourceSpan, Subtitle, TcyPart, TitleItem, TitlePage, TitlePageKind,
};
pub use engine::{Engine, Mode};
pub use font::{FontData, FontId};
pub use jlreq::{KinsokuLevel, Reduction};
pub use length::{Length, Scaled, Sp};
pub use settings::{
    Binding, BracketOverhang, Columns, Direction, FolioMark, FolioOrder, FolioPosition, FolioStyle, FontRule, FontSet,
    FontShape, FontWeight, FontWidth, GroupRubySpacing, HeadingLineGap, HeadingRules, JukugoMethod, Lang, LineBreaking,
    LineSpacing, MarkPlacement, NoteNumberStyle, NoteNumbering, NoteReset, NoteStyle, Notes, Numbering, PageMode,
    PageSpec, Pagination, PaperSize, ParallelArea, ParallelNotes, RubyLineEdge, RubyOverhang, RubyReach, RubyRules,
    Rules, Script, Settings, SidenoteSide, StyledFont, TcyFit,
};
