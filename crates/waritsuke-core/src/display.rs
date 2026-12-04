//! 組版の結果（表示リスト）。Qt にも PDF にも依存しない。
//!
//! 座標はページの左上を原点、右と下を正にする（Qt と同じ）。単位は sp。

use crate::doc::SourceSpan;
use crate::font::{FontData, FontId};
use crate::length::{Scaled, Sp};
use crate::settings::FolioStyle;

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
    /// 本文（版面の中のもの）。
    pub items: Vec<DisplayItem>,
    /// ページの飾り（柱・ノンブルなど版面の外のもの。[`crate::Decorate`]）。文字の選択・コピーの対象にせず、
    /// PDF では本文の構造に入れない（`Artifact`）。
    pub decorations: Vec<DisplayItem>,
    /// 本の中の位置と左右。ページなしのモードでは `None`。
    pub place: Option<PagePlace>,
    /// ノンブル。ページなしのモードと、ノンブルを付けないページでは `None`。
    pub folio: Option<Folio>,
    /// ページの領域の矩形（ページの座標）。重ねて描くものの置き場所（[`crate::Anchor::Region`]）と、飾りの
    /// 置き場所に使う。ページなしのモードでは、版面と段だけ（区画の中の位置）。
    pub regions: Vec<(Region, Rect)>,
    /// ページの内容のハッシュ。前の結果と比べて、描き直すページを決めるのに使う。
    pub fingerprint: u64,
}

impl Page {
    /// 描く順の表示の要素：本文の下に重ねるもの（[`PlacedObject::depth`] の小さい順）、本文と飾り、本文の上に
    /// 重ねるもの。同じ深さのものは本文、飾りの順。
    pub fn all_items(&self) -> impl Iterator<Item = &DisplayItem> {
        let mut all: Vec<&DisplayItem> = self.items.iter().chain(&self.decorations).collect();
        all.sort_by_key(|i| match i {
            DisplayItem::Object(o) => o.depth,
            _ => 0,
        });
        all.into_iter()
    }

    /// 領域 `r` の矩形。
    pub fn region(&self, r: Region) -> Option<Rect> {
        self.regions.iter().find(|(k, _)| *k == r).map(|(_, rect)| *rect)
    }
}

/// ページの領域。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Region {
    /// 紙の全体。
    Paper,
    /// 基本版面（すべての段と段間、版面の中の並列注の領域を含む）。
    TextBlock,
    /// 段（0 始まり）。本文の行の置き場所の全体（並列注の領域は除く）。
    Column(u32),
    /// 組み込みのノンブル（[`crate::Pagination::folio_marks`] の何番目か）の字の枠。置かないページにはない。
    Folio(u32),
}

/// ページの本の中の位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PagePlace {
    /// 本の中の物理的な位置（1 は最初の紙葉の表。[`crate::Pagination::first_page`] から数える）。
    pub number: u32,
    /// 見開きの左右。`number` と綴じ方から決まる。
    pub side: PageSide,
}

impl PagePlace {
    /// 紙葉の表（おもて）のページ（奇数ページ）か。
    pub fn is_recto(self) -> bool {
        self.number % 2 == 1
    }
}

/// 見開きの左右。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageSide {
    Left,
    Right,
}

/// ノンブル（ページに印刷する番号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Folio {
    pub number: u32,
    pub style: FolioStyle,
}

impl Folio {
    /// 印刷する文字列。ローマ数字では 0 は空文字列、4000 以上はアラビア数字で書く。
    pub fn label(self) -> String {
        let n = self.number;
        match self.style {
            FolioStyle::Arabic => n.to_string(),
            FolioStyle::Kanji => n
                .to_string()
                .chars()
                .map(|d| ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'][d as usize - '0' as usize])
                .collect(),
            FolioStyle::RomanLower if n >= 4000 => n.to_string(),
            FolioStyle::RomanLower => {
                const R: [(u32, &str); 13] = [
                    (1000, "m"),
                    (900, "cm"),
                    (500, "d"),
                    (400, "cd"),
                    (100, "c"),
                    (90, "xc"),
                    (50, "l"),
                    (40, "xl"),
                    (10, "x"),
                    (9, "ix"),
                    (5, "v"),
                    (4, "iv"),
                    (1, "i"),
                ];
                let (mut n, mut s) = (n, String::new());
                for (v, r) in R {
                    while n >= v {
                        s.push_str(r);
                        n -= v;
                    }
                }
                s
            }
        }
    }
}

/// 表示の要素。後の版で、罫、パス、画像を足す。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisplayItem {
    Glyphs(GlyphRun),
    /// 塗りつぶした矩形（罫）。続けたダッシュの字面の間を埋めるほか（[`crate::Rules::connect_dashes`]）、
    /// ページの飾りの下線・罫などに使う（[`crate::Canvas::rule`]）。
    Rule(Rule),
    /// 外部オブジェクト（[`crate::Object`]）。
    Object(PlacedObject),
}

/// 置いた外部オブジェクト。中身を `rect` に収めて描くのは表示の層。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlacedObject {
    pub key: String,
    pub alt: String,
    pub rect: Rect,
    /// 重なりの順（[`Page::all_items`]）。本文の層は 0、本文の下に重ねるものは負、上に重ねるものは正。
    pub depth: i32,
}

/// 塗りつぶした矩形。位置はページの左上からの左上の角。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    pub x: Sp,
    pub y: Sp,
    pub width: Sp,
    pub height: Sp,
}

/// 矩形。位置はページの左上からの左上の角。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: Sp,
    pub y: Sp,
    pub width: Sp,
    pub height: Sp,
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
    /// この字形の並びが表す文字列（論理順）。字形ごとの部分は [`PositionedGlyph::cluster`] で引く
    /// （[`GlyphRun::glyph_text`]）。コピー、PDF の文字の情報などに使う。
    pub text: String,
    pub role: RunRole,
    /// この字形の並びを作った原稿の範囲。
    pub source: SourceSpan,
}

impl GlyphRun {
    /// `k` 番目の字形が表す文字列。同じクラスタ（合字、一字を複数の字形で描くもの）の二つ目以降の字形は空。
    ///
    /// 本文（[`RunRole::Text`]）では、前に区切りが付くことがある：欧文の語の間の空白は次の語の最初の字形に
    /// `' '` として、段落の始まりと強制改行は次の字の最初の字形に `'\n'` として付く（空白・改行には字形が
    /// ないため）。選んだ範囲の文字列を作るときは、最初の字形の区切りを除く。
    pub fn glyph_text(&self, k: usize) -> &str {
        let start = self.glyphs[k].cluster as usize;
        if k > 0 && self.glyphs[k - 1].cluster as usize == start {
            return "";
        }
        let end =
            self.glyphs[k + 1..].iter().map(|g| g.cluster as usize).find(|&c| c != start).unwrap_or(self.text.len());
        &self.text[start..end]
    }
}

/// 字形の並びの役割。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RunRole {
    /// 本文の字（割注・縦中横・ルビの親文字・字取りを含む）。
    Text,
    /// ルビ。
    Ruby,
    /// 圏点の記号。
    Emphasis,
    /// 注の合印（行の中・行間）。
    NoteMark,
    /// 欧文の語の中で改行したとき、行末に足したハイフン（原稿にない字）。
    Hyphen,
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
    /// この字形の文字列の、[`GlyphRun::text`] の中の始まり（バイト）。並びの中で減らない。同じクラスタの字形は
    /// 同じ値。
    pub cluster: u32,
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
