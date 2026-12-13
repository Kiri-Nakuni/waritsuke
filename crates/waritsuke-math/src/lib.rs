//! MathML の数式を、OpenType の MATH テーブルを持つフォントで組み、コアと同じ単位（[`Sp`]）の字形と矩形で返す。
//!
//! コアはこのクレートに依存しない。組版の中から数式を組む口と、結果を表示リストに載せる形は docs/design-math.md に
//! ある（まだつないでいない）。TeX の数式は読まない。MathML に直すのは入力の層の仕事。
//!
//! 数式の組版は [formulary](https://github.com/ophymx/formulary) で行う。取り替えられるように、その型は公開の API に
//! 出さない。

use std::collections::BTreeSet;
use std::fmt;

use formulary::ast::{MathRoot, Node};
use skrifa::{FontRef, MetadataProvider};
use waritsuke_core::{Color, FontData, FontId, Rect, Scaled, Sp};

/// 数式の組み手。フォント一つにつき一つ作り、使い回す（フォントの表を読むのは作るときだけ）。
pub struct MathFont<'a> {
    font: formulary::MathFont<'a>,
    charmap: skrifa::charmap::Charmap<'a>,
    id: FontId,
}

impl<'a> MathFont<'a> {
    /// MATH テーブルのないフォントは [`Error::NoMathTable`]。
    pub fn new(data: &'a FontData) -> Result<MathFont<'a>, Error> {
        let font = formulary::MathFont::new(data.bytes(), data.index()).map_err(|e| match e {
            formulary::FontError::NoMathTable => Error::NoMathTable,
            formulary::FontError::Face(why) => Error::Font(why),
        })?;
        let face = FontRef::from_index(data.bytes(), data.index()).map_err(|e| Error::Font(e.to_string()))?;
        Ok(MathFont { font, charmap: face.charmap(), id: data.id() })
    }

    /// `<math>` を根とする MathML を、字の大きさ `size` で組む。行中の式か別行の式かは `display` 属性で決まる。
    ///
    /// XML として読めなければ誤り。知らない要素と、フォントにない字は、残りを組んだうえで
    /// [`MathLayout::warnings`] に入れる。
    pub fn layout(&self, mathml: &str, size: Sp) -> Result<MathLayout, Error> {
        let root = formulary::parse(mathml).map_err(|e| Error::MathMl(e.to_string()))?;
        // formulary は 1 単位を CSS の px とみなして `pt`・`px` の長さを解く。1in = 72.27pt = 96px。
        let px = Sp::PT.0 as f64 * 72.27 / 96.0;
        let options = formulary::LayoutOptions { font_size: (size.0 as f64 / px) as f32 };
        let laid = formulary::layout(&root, &self.font, &options);
        let sp = |v: f32| Sp((f64::from(v) * px).round() as i64);
        let rect = |x, y, w, h| Rect { x: sp(x), y: sp(y), width: sp(w), height: sp(h) };
        let items = laid.items.iter().filter_map(|item| match *item {
            formulary::Item::Glyph { id, x, y, size, advance, color, mirrored } => Some(MathItem::Glyph(MathGlyph {
                id: id.0,
                x: sp(x),
                y: sp(y),
                size: sp(size),
                advance: sp(advance),
                color: color.map(paint),
                mirrored,
            })),
            formulary::Item::Rule { x, y, w, h, color } => {
                Some(MathItem::Rule { rect: rect(x, y, w, h), color: color.map(paint) })
            }
            formulary::Item::Background { x, y, w, h, color } => {
                Some(MathItem::Rule { rect: rect(x, y, w, h), color: Some(paint(color)) })
            }
            _ => None,
        });
        Ok(MathLayout {
            font: self.id,
            width: sp(laid.width),
            ascent: sp(laid.ascent),
            descent: sp(laid.descent),
            items: items.collect(),
            warnings: self.warnings(&root),
        })
    }

    fn warnings(&self, root: &MathRoot) -> Vec<Warning> {
        let mut missing = BTreeSet::new();
        let mut check = |text: &str| {
            missing.extend(text.chars().filter(|&c| !is_invisible(c) && self.charmap.map(c).is_none()));
        };
        root.children.iter().for_each(|n| each_text(n, &mut check));
        let structure = root.warnings.iter().map(|w| match w {
            formulary::Warning::UnknownElement { element } => Warning::UnknownElement(element.clone()),
            formulary::Warning::InvalidStructure { element, detail } => {
                Warning::InvalidStructure { element: element.clone(), detail: detail.clone() }
            }
        });
        structure.chain(missing.into_iter().map(Warning::MissingGlyph)).collect()
    }
}

/// 組んだ数式。原点は左端の基準線の上で、x は右、y は下に増える（横書き。縦組で倒すのは置く側）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MathLayout {
    /// [`MathGlyph::id`] の属するフォント。
    pub font: FontId,
    pub width: Sp,
    /// 基準線から上・下への大きさ（どちらも正）。
    pub ascent: Sp,
    pub descent: Sp,
    /// 描く順（先のものが下）。
    pub items: Vec<MathItem>,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MathItem {
    Glyph(MathGlyph),
    /// 塗りつぶした矩形（分数の線、根号の線、背景）。`color` の `None` は本文の字の色。
    Rule {
        rect: Rect,
        color: Option<(Color, Scaled)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MathGlyph {
    pub id: u16,
    /// 字形の原点。
    pub x: Sp,
    pub y: Sp,
    /// 字の大きさ（添え字では数式の字の大きさより小さい）。
    pub size: Sp,
    pub advance: Sp,
    /// 色と不透明度（0〜1）。`None` は本文の字の色。
    pub color: Option<(Color, Scaled)>,
    /// 送り幅の中央で左右を反転して描く（右から左へ書く数式の根号）。
    pub mirrored: bool,
}

/// 組めたが、そのとおりには描けない所。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Warning {
    /// 数式のフォントにない字。描かれず、幅も取らない。
    MissingGlyph(char),
    /// 知らない要素。中身を並べて組んだ。
    UnknownElement(String),
    /// 子の数などが合わない要素。中身を並べて組んだ。
    InvalidStructure { element: String, detail: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// フォントとして読めない。
    Font(String),
    /// MATH テーブルがない。
    NoMathTable,
    /// XML として読めない。
    MathMl(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Font(why) => write!(f, "数式のフォントを読めない：{why}"),
            Error::NoMathTable => write!(f, "数式のフォントに MATH テーブルがない"),
            Error::MathMl(why) => write!(f, "MathML を読めない：{why}"),
        }
    }
}

impl std::error::Error for Error {}

fn paint(c: formulary::Color) -> (Color, Scaled) {
    let unit = |v: u8| Scaled(i32::from(v) * Scaled::ONE.0 / 255);
    (Color::Srgb { r: unit(c.r), g: unit(c.g), b: unit(c.b) }, unit(c.a))
}

/// 字形がなくてもよい字：空白と、見えない演算子（関数の適用、見えない積・区切り・和）。
fn is_invisible(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}'..='\u{2064}')
}

/// `node` の中の、組む字をすべてたどる。
fn each_text(node: &Node, f: &mut dyn FnMut(&str)) {
    match node {
        Node::Identifier(t) | Node::Number(t) | Node::Text(t) | Node::Operator { text: t, .. } => f(t),
        Node::Row(c)
        | Node::Sqrt(c)
        | Node::Phantom(c)
        | Node::Styled { children: c, .. }
        | Node::Padded { children: c, .. } => c.iter().for_each(|n| each_text(n, f)),
        Node::Frac { num: a, den: b, .. } | Node::Root { base: a, index: b } => {
            each_text(a, f);
            each_text(b, f);
        }
        Node::Scripts { base, sub: a, sup: b } | Node::UnderOver { base, under: a, over: b, .. } => {
            each_text(base, f);
            a.iter().chain(b).for_each(|n| each_text(n, f));
        }
        Node::MultiScripts { base, post, pre } => {
            each_text(base, f);
            post.iter().chain(pre).flat_map(|(a, b)| a.iter().chain(b)).for_each(|n| each_text(n, f));
        }
        Node::Table { rows, .. } => rows.iter().flatten().for_each(|cell| each_text(&cell.content, f)),
        Node::Space { .. } => {}
    }
}
