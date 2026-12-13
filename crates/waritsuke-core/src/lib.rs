//! Waritsuke の組版の本体。
//!
//! 構造化された文書（[`Document`]）を受け取り、JLReq に従って縦組・横組で組む。
//! Qt にも原稿の記法にも依存せず、入出力もしない。
//!
//! 列挙型の `#[non_exhaustive]`：選択肢が JLReq（または論理：左右、縦横など）で決まっているものには付けず、
//! 利用者が網羅的に `match` できる。Waritsuke の版が上がると選択肢が増えるもの（表示の要素、診断、ブロック・
//! インラインの種類、組み方・ページのモード、長さの単位、ノンブルの位置・書き方、見出しの形・段抜きなど）には
//! 付ける。

#![forbid(unsafe_code)]

mod code;
mod color;
mod compile;
mod counters;
mod decor;
mod display;
mod doc;
mod engine;
mod font;
mod formula;
mod generate;
mod jlreq;
mod length;
mod line;
mod message;
mod notes;
mod numbering;
mod page;
mod para;
mod parallel;
mod ruby;
mod settings;
mod shape;
mod special;
mod stack;
mod table;
#[cfg(test)]
mod tests;

pub use code::{CodeBlock, CodeLine, CodeStyle, FontFeature, JaWidth, Verbatim};
pub use color::{Apocrypha, Color, ColorEntry, ColorId, Fill, Paint, Stroke};
pub use decor::{Canvas, Decorate, PageInfo, Text, TextStyle};
pub use display::{
    AnchorPlace, Diagnostic, DiagnosticKind, DisplayItem, Folio, GlyphRun, Layout, LayoutDiff, LineItem, Page,
    PagePlace, PageSide, PlacedFormula, PlacedObject, PositionedGlyph, Rect, Region, Rotation, RuleItem, RunRole, Wave,
};
pub use doc::{
    Align, Anchor, Block, BlockLines, BlockObject, Bracket, BracketKind, Caption, CaptionSide, CounterDef,
    CounterRefText, CounterText, DiscPart, Document, Edge, Float, FloatArea, FloatOffset, Frame, Furiwake, Heading,
    HeadingForm, HeadingPunctuation, HeadingSpan, Inline, InlineKind, InlineObject, InlineStyle, LabelAlign,
    LabelContent, LabelPart, Layer, Leader, LineStyle, ListLabel, Note, NoteKind, Object, ObjectWrap, Overlay,
    PageBreak, PageRef, Paragraph, ParagraphStyle, PlaceRef, Placement, Plane, Quote, Reference, Ruby, RubyKind,
    RubyPair, RubyPosition, ScriptColumn, ScriptedBase, Separator, Side, SourceSpan, Subtitle, TabAlign, TabStop,
    TcyPart, TextRole, TitleItem, TitlePage, TitlePageKind, WrapSide,
};
pub use engine::{Engine, Mode};
pub use font::{FontData, FontId};
pub use formula::{Formula, FormulaContext, FormulaItem, FormulaLayout, FormulaProblem, Formulas};
pub use generate::{
    Contents, ContentsEntry, Generate, IndexEntry, IndexItem, IndexSpec, IndexTerm, PageList, default_contents,
    default_index, index_group, index_order,
};
pub use jlreq::{KinsokuLevel, Reduction};
pub use length::{Length, Scaled, Sp};
pub use message::{FaceRequest, Localize, Message, ReferenceKind};
pub use numbering::{NUMBER_TOKENS, format_number};
pub use settings::{
    Binding, BracketOverhang, Columns, CompilePenalties, CompileStyle, Direction, FamilyLink, FigureLines, FolioMark,
    FolioOrder, FolioPosition, FolioStyle, FontRule, FontSet, FontShape, FontWeight, FontWidth, GroupRubySpacing,
    HeadingLineGap, HeadingRules, JukugoMethod, LineAdjust, LineBreaking, LineNumbers, LineSpacing, MarkPlacement,
    NoteNumberStyle, NoteNumbering, NoteReset, NoteSettings, NoteStyle, Numbering, PageMode, PageSpec, Pagination,
    PaperSize, ParallelArea, ParallelNotes, Relayout, RubyLineEdge, RubyOverhang, RubyReach, RubyRules, Rules, Script,
    Settings, SidenoteSide, StyledFont, TcyFit,
};
pub use special::{BlockSpan, InlineSpan, Special, SpecialItem, SpecialRole};
pub use table::{
    CellAlign, CellPadding, CellRules, CellVAlign, ColumnWidth, Corner, RuleWeight, Table, TableCell, TableColumn,
    TablePlacement, TableRow, TableRule, TableRules, TableStyle,
};
