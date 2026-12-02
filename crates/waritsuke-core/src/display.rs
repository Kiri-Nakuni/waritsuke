//! 組版の結果（表示リスト）。Qt にも PDF にも依存しない。
//!
//! 座標はページの左上を原点、右と下を正にする（Qt と同じ）。単位は sp。

use crate::doc::SourceSpan;
use crate::font::{FontData, FontId};
use crate::length::{Scaled, Sp};

/// 組版の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub pages: Vec<Page>,
    /// 表示リストが参照するフォント。
    pub fonts: Vec<FontData>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Layout {
    /// `id` のフォント。
    pub fn font(&self, id: FontId) -> Option<&FontData> {
        self.fonts.iter().find(|f| f.id() == id)
    }
}

/// ページ。ページなしのモードでは、一定の行数ごとの区画（区画の間に空きはない）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub width: Sp,
    pub height: Sp,
    pub items: Vec<DisplayItem>,
    /// ページの内容のハッシュ。前の結果と比べて、描き直すページを決めるのに使う。
    pub fingerprint: u64,
}

/// 表示の要素。後の版で、罫、パス、画像を足す。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisplayItem {
    Glyphs(GlyphRun),
}

/// 同じフォント・大きさ・向きの字形の並び。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphRun {
    pub font: FontId,
    /// 字の大きさ（em の大きさ）。
    pub size: Sp,
    pub rotation: Rotation,
    /// 字形の横（字形自身の x 方向）の倍率。1 は `Scaled::ONE`。縦中横を一字分に縮めるときに使う。
    pub x_scale: Scaled,
    pub glyphs: Vec<PositionedGlyph>,
    /// この字形の並びを作った原稿の範囲。
    pub source: SourceSpan,
}

/// 字形の向き。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rotation {
    /// そのまま。
    Upright,
    /// 字形の原点を中心に、時計回りに 90° 回して描く（縦組の欧文）。
    Clockwise90,
}

/// 字形とその原点（基準線上の水平の原点）の、ページの中の位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PositionedGlyph {
    pub id: u32,
    pub x: Sp,
    pub y: Sp,
}

/// 組版の診断（警告と誤り）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub source: SourceSpan,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// 設定の誤り（フォントを読めない、版面がページに収まらない など）。
    Settings,
    /// 入力が組版の前提を満たさない（ルビの親文字が一字でない など）。
    Input,
    /// フォントに字形がない。
    MissingGlyph,
    /// 行が行長に収まらない（調整の限度を超えた）。
    Overfull,
}
