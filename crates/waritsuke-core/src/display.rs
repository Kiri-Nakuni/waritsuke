//! 組版の結果（表示リスト）。Qt にも PDF にも依存しない。
//!
//! 座標はページの左上を原点、右と下を正にする（Qt と同じ）。単位は sp。

use crate::doc::SourceSpan;
use crate::font::{FontData, FontId};
use crate::length::{Scaled, Sp};
use crate::settings::FolioStyle;

/// 組版の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Layout {
    pub pages: Vec<Page>,
    /// 文書の設定のフォント（[`crate::FontSet`] の全部。表示リストで使ったかによらず、重複は除く）。表示リストが
    /// 参照するフォントは、すべてこの中にある。
    pub fonts: Vec<FontData>,
    pub diagnostics: Vec<Diagnostic>,
    /// アンカー（[`crate::InlineKind::Anchor`]）と名前の付いた外部オブジェクトの、置かれたページ（文書の順。同じ名前は
    /// 最初のもの）。
    pub anchors: Vec<AnchorPlace>,
    /// 色の表（[`crate::Paint::color`] の番号で引く）。文書の中で最初に使った順。色を使わない文書では空。
    pub colors: Vec<crate::ColorEntry>,
    /// 構造の節（[`crate::Paragraph::spans`]・[`crate::Document::spans`]）。原稿の順（外の節が内の節より前）。
    /// 字形の並びは [`GlyphRun::special`] でこの番号を指す。
    pub specials: Vec<crate::SpecialItem>,
}

/// アンカーの置かれたページ。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub struct AnchorPlace {
    pub name: String,
    /// ページの番号（0 始まり）と、そのページのノンブル（ページなしのモードでは `None`）。
    pub page: usize,
    pub folio: Option<Folio>,
    /// 段の番号と、版面の行送り方向の始まりからの位置（行・外部オブジェクトの始まり）。
    pub column: usize,
    pub offset: crate::Sp,
}

impl Layout {
    /// `id` のフォント。
    pub fn font(&self, id: FontId) -> Option<&FontData> {
        self.fonts.iter().find(|f| f.id() == id)
    }

    /// 前の結果 `previous` からの差分。ページは番号ごとに [`Page::fingerprint`] で比べる（前にページが入れば、
    /// 後ろのページはすべて変わったことになる。ノンブルが変わるので、どのみち描き直す）。
    pub fn diff(&self, previous: &Layout) -> LayoutDiff {
        let changed = self
            .pages
            .iter()
            .enumerate()
            .filter(|(i, p)| previous.pages.get(*i).is_none_or(|q| q.fingerprint() != p.fingerprint()))
            .map(|(i, _)| i)
            .collect();
        let new_fonts = self.fonts.iter().map(FontData::id).filter(|id| previous.font(*id).is_none()).collect();
        LayoutDiff {
            page_count: self.pages.len(),
            changed,
            new_fonts,
            diagnostics_changed: self.diagnostics != previous.diagnostics,
            colors_changed: self.colors != previous.colors,
            specials_changed: self.specials != previous.specials,
        }
    }
}

/// 組版の結果の差分（[`Layout::diff`]）。組版と表示が別のプロセスにあるとき、変わったものだけを送るのに使う。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub struct LayoutDiff {
    /// 新しいページの数。これより後ろの前のページは消えた。
    pub page_count: usize,
    /// 描き直すページの番号（昇順）。前の結果になかったページを含む。
    pub changed: Vec<usize>,
    /// 前の結果になかったフォント（表示の側へ一度だけバイト列を送る）。
    pub new_fonts: Vec<FontId>,
    /// 診断が変わったか。
    pub diagnostics_changed: bool,
    /// 色の表（[`Layout::colors`]）が変わったか。変われば、番号の指す色が変わるので全ページを描き直す。
    pub colors_changed: bool,
    /// 構造の節（[`Layout::specials`]）が変わったか。節の番号が変わったページは [`LayoutDiff::changed`] にも入る。
    pub specials_changed: bool,
}

/// ページ。ページなしのモードでは、ブロック一つずつの区画（区画の間に空きはない）。区画の大きさは中身に合わせ、
/// 横組は高さ、縦組は幅が変わる（縦組の字の位置は区画の右端から測る）。文書の末尾にまとめる後注・脚注も一つの
/// 区画。区画を並べる・隠すのは使う側に任せる（隠しても組み直さずに済む）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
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
    /// ページの地の色（[`crate::PageSpec::color`]・[`crate::Block::PageColor`]）。`None` は塗らない。描く側は、
    /// ほかのすべて（本文の下に重ねるものも）より下に、紙の全体を塗る。
    pub color: Option<crate::Paint>,
}

impl Page {
    /// ページの内容のハッシュ。前の結果と比べて、描き直すページを決めるのに使う（[`Layout::diff`]）。描いた
    /// 結果が同じなら同じ値になる。
    ///
    /// 求め方：XXH3（64 ビット、シードは 0）に、Rust の [`Hash`] で次の順に入れる。同じ版の Waritsuke の中で
    /// 安定する（版をまたいで比べない）。
    /// 1. `(width, height, place, folio)`
    /// 2. `regions`
    /// 3. `items`、`decorations` の要素を順に。字形の並びはフォント、大きさ、回転、横の倍率、字形、文字列、
    ///    役割、原稿の位置、塗り、線、構造の節の順。罫と外部オブジェクトはそのもの。
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        fn hash_item(item: &DisplayItem, h: &mut impl Hasher) {
            match item {
                DisplayItem::Formula(f) => {
                    (f.rect, &f.source, &f.alt, f.special, f.separator, f.items.len()).hash(h);
                    for child in &f.items {
                        hash_item(child, h);
                    }
                }
                DisplayItem::Glyphs(r) => {
                    r.font.hash(h);
                    r.size.hash(h);
                    r.rotation.hash(h);
                    r.vertical.hash(h);
                    r.x_scale.hash(h);
                    r.y_scale.hash(h);
                    r.glyphs.hash(h);
                    r.text.hash(h);
                    r.role.hash(h);
                    r.source.hash(h);
                    r.fill.hash(h);
                    r.stroke.hash(h);
                    r.special.hash(h);
                }
                DisplayItem::Rule(r) => r.hash(h),
                DisplayItem::Wave(w) => w.hash(h),
                DisplayItem::Line(l) => l.hash(h),
                DisplayItem::Object(o) => o.hash(h),
            }
        }
        let mut h = xxhash_rust::xxh3::Xxh3::new();
        (self.width, self.height, self.place, self.folio, self.color).hash(&mut h);
        self.regions.hash(&mut h);
        for item in self.items.iter().chain(&self.decorations) {
            hash_item(item, &mut h);
        }
        h.finish()
    }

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

    /// 描く順の表示の要素。数式は中の字形と罫に開く。
    pub fn primitives(&self) -> impl Iterator<Item = &DisplayItem> {
        self.all_items().flat_map(|item| match item {
            DisplayItem::Formula(f) => f.items.as_slice(),
            _ => std::slice::from_ref(item),
        })
    }

    /// 領域 `r` の矩形。
    pub fn region(&self, r: Region) -> Option<Rect> {
        self.regions.iter().find(|(k, _)| *k == r).map(|(_, rect)| *rect)
    }
}

/// ページの領域。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum Region {
    /// 紙の全体。
    Paper,
    /// 基本版面（すべての段と段間、版面の中の並列注の領域を含む）。
    TextBlock,
    /// 段（0 始まり）。本文の行の置き場所の全体（並列注の領域は除く）。
    Column(u32),
    /// 組み込みのノンブル（[`crate::Pagination::folio_marks`] の何番目か）の字の枠。置かないページにはない。
    Folio(u32),
    /// 段（0 始まり）の末尾の注の領域（横組の脚注、縦組の傍注。区切りの罫から段の末尾まで）。注を置いた段にだけ
    /// ある。
    Notes(u32),
    /// 本文と並ぶ並列注の領域（縦組の頭注・脚注、横組の傍注。[`crate::NoteSettings`] の領域の設定から決まる）。
    /// 領域を設けた注の種類だけある。
    Parallel(crate::NoteKind),
    /// 飾りが名前を付けて公開した領域（柱など。[`crate::Canvas::region`]）。
    Named(String),
}

/// ページの本の中の位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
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
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub enum PageSide {
    Left,
    Right,
}

/// ノンブル（ページに印刷する番号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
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
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub enum DisplayItem {
    /// 行中の数式。
    Formula(PlacedFormula),
    Glyphs(GlyphRun),
    /// 塗りつぶした矩形（罫）。続けたダッシュの字面の間を埋めるほか（[`crate::Rules::connect_dashes`]）、
    /// ページの飾りの下線・罫などに使う（[`crate::Canvas::rule`]）。
    Rule(RuleItem),
    /// 外部オブジェクト（[`crate::Object`]）。
    Object(PlacedObject),
    /// 波線（傍線・打ち消し線、[`crate::LineStyle::Wavy`]）。
    Wave(Wave),
    /// 線分（表の斜めの線、飾りの線など）。
    Line(LineItem),
}

/// 行中に置いた数式。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct PlacedFormula {
    /// 式の直前の改行か空白。本文と続けてコピーするときに使う。
    pub separator: Option<char>,
    pub rect: Rect,
    pub source: String,
    pub alt: String,
    /// `Glyphs` と `Rule` だけ。ページの座標。
    pub items: Vec<DisplayItem>,
    pub special: Option<u32>,
}

/// 線分：`from` から `to` へ、太さ `thickness` の線を引く（端は切りっぱなし）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct LineItem {
    pub from: (Sp, Sp),
    pub to: (Sp, Sp),
    pub thickness: Sp,
    /// 線の色（`None` は不透明の黒）。
    pub stroke: Option<crate::Paint>,
    /// 包む一番内側の構造の節（[`Layout::specials`] の番号）。
    pub special: Option<u32>,
}

impl LineItem {
    pub(crate) fn new(from: (Sp, Sp), to: (Sp, Sp), thickness: Sp, stroke: Option<crate::Paint>) -> LineItem {
        LineItem { from, to, thickness, stroke, special: None }
    }
}

/// 波線：矩形 `rect` の長い方の辺に沿って、`rect` の中に収まる正弦波を、太さ `thickness` の線で引く。波の
/// 一周期の長さは `wavelength`。波の振幅は、短い方の辺から太さを引いた長さの半分。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct Wave {
    pub rect: Rect,
    pub thickness: Sp,
    pub wavelength: Sp,
    /// 線の色（`None` は不透明の黒）。
    pub stroke: Option<crate::Paint>,
    /// 包む一番内側の構造の節（[`Layout::specials`] の番号）。
    pub special: Option<u32>,
}

impl Wave {
    /// 線の中心を通る点の列（一周期を 16 に分けた折れ線）。描く側は、これを太さ `thickness` の線でつなぐ。
    pub fn centerline(&self) -> Vec<(Sp, Sp)> {
        let r = self.rect;
        let horizontal = r.width >= r.height;
        let (len, cross) = if horizontal { (r.width, r.height) } else { (r.height, r.width) };
        let amp = (cross - self.thickness).0 as f64 / 2.0;
        let step = (self.wavelength.0 / 16).max(1);
        let n = (len.0 + step - 1) / step;
        (0..=n)
            .map(|k| {
                let along = (k * step).min(len.0);
                let phase = along as f64 / self.wavelength.0.max(1) as f64 * std::f64::consts::TAU;
                let off = Sp((amp * phase.sin()).round() as i64) + cross.half();
                if horizontal { (r.x + Sp(along), r.y + off) } else { (r.x + off, r.y + Sp(along)) }
            })
            .collect()
    }
}

/// 置いた外部オブジェクト。中身を `rect` に収めて描くのは表示の層。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct PlacedObject {
    pub key: String,
    pub alt: String,
    /// 中身の種類（[`crate::Object::media`]）。
    pub media: Option<String>,
    pub rect: Rect,
    /// 重なりの順（[`Page::all_items`]）。本文の層は 0、本文の下に重ねるものは負、上に重ねるものは正。
    pub depth: i32,
    /// 描く範囲を、この矩形の中に限る（途中で断つリーダーの画像、[`crate::Leader::Image`]）。`None` は `rect` の全体。
    pub clip: Option<Rect>,
    /// 包む一番内側の構造の節（[`Layout::specials`] の番号）。
    pub special: Option<u32>,
}

/// 矩形。位置はページの左上からの左上の角。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct Rect {
    pub x: Sp,
    pub y: Sp,
    pub width: Sp,
    pub height: Sp,
}

/// 同じフォント・大きさ・向きの字形の並び。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct GlyphRun {
    pub font: FontId,
    /// 字の大きさ（em の大きさ）。
    pub size: Sp,
    pub rotation: Rotation,
    /// 縦書きとして整形した、上から下へ送る字形（縦組の和文。`vert` などを適用したもの）か。縦中横と倒した欧文は
    /// `false`。縦書きのフォント（PDF の Identity-V など）で書くかを決めるのに使う。位置は `false` の字形と同じく、
    /// 字形の水平の原点。
    pub vertical: bool,
    /// 字形の横・縦（字形自身の x・y 方向）の倍率。1 は `Scaled::ONE`。縦中横を一字分に縮めるときと、振分けの
    /// 括弧を伸ばすときに使う。字形は、置く位置（[`PositionedGlyph`] の x・y）を原点に伸縮する。
    pub x_scale: Scaled,
    pub y_scale: Scaled,
    pub glyphs: Vec<PositionedGlyph>,
    /// この字形の並びが表す文字列（論理順）。字形ごとの部分は [`PositionedGlyph::cluster`] で引く
    /// （[`GlyphRun::glyph_text`]）。コピー、PDF の文字の情報などに使う。
    pub text: String,
    pub role: RunRole,
    /// この字形の並びを作った原稿の範囲。
    pub source: SourceSpan,
    /// 字の塗り（`None` は不透明の黒）。
    pub fill: Option<crate::Paint>,
    /// 字の輪郭の線と太さ（`None` は引かない）。
    pub stroke: Option<(crate::Paint, Sp)>,
    /// この字形の並びを包む一番内側の構造の節（[`Layout::specials`] の番号）。節の境で並びを分ける。
    pub special: Option<u32>,
}

/// 塗りつぶした矩形（罫、[`DisplayItem::Rule`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub struct RuleItem {
    pub rect: Rect,
    /// 塗り（`None` は不透明の黒）。
    pub fill: Option<crate::Paint>,
    /// 包む一番内側の構造の節（[`Layout::specials`] の番号）。
    pub special: Option<u32>,
}

impl RuleItem {
    pub(crate) fn new(rect: Rect, fill: Option<crate::Paint>, special: Option<u32>) -> RuleItem {
        RuleItem { rect, fill, special }
    }
}

impl GlyphRun {
    /// `k` 番目の字形が表す文字列。同じクラスタ（合字、一字を複数の字形で描くもの）の二つ目以降の字形は空。
    ///
    /// 本文（[`RunRole::Text`]）では、前に区切りが付くことがある：欧文の語の間の空白は次の語の最初の字形に
    /// `' '` として、段落の始まりと強制改行は次の字の最初の字形に `'\n'` として付く（空白・改行には字形が
    /// ないため）。選んだ範囲の文字列を作るときは、最初の字形の区切りを除く。
    ///
    /// # Panics
    ///
    /// `k` が `glyphs` の範囲の外なら（スライスの添字と同じ）。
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
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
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
    /// タブのリーダーの字（[`crate::Leader::Char`]、原稿にない字）。
    Leader,
    /// 行中の数式の字形。
    Formula,
}

/// 字形の向き。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub enum Rotation {
    /// そのまま。
    Upright,
    /// 字形の原点を中心に、時計回りに 90° 回して描く（縦組の欧文）。
    Clockwise90,
}

/// 字形とその原点（基準線上の水平の原点）の、ページの中の位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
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
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub source: SourceSpan,
    pub message: crate::Message,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// 設定の誤り（フォントを読めない、版面がページに収まらない など）。フォントを読めないときだけは組版を
    /// 打ち切り、[`Layout::pages`] は空になる。ほかの診断では、診断を足して組版を続ける。
    Settings,
    /// 入力が組版の前提を満たさない（ルビの親文字が一字でない など）。
    Input,
    /// フォントに字形がない。
    MissingGlyph,
    /// 行が行長に収まらない（調整の限度を超えた）。
    Overfull,
}
