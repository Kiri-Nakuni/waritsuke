//! MathML の数式を、OpenType の MATH テーブルを持つフォントで組み、コアと同じ単位（[`Sp`]）の字形と矩形で返す。
//!
//! [`MathMl`] を [`waritsuke_core::Engine::set_formulas`] に渡すと行中の式を組める。TeX の数式は読まない。
//!
//! 数式の組版は [formulary](https://github.com/ophymx/formulary) で行う。取り替えられるように、その型は公開の API に
//! 出さない。

use std::collections::BTreeSet;
use std::fmt;

use formulary::ast::{DisplayMode, MathRoot, Node};
use skrifa::{FontRef, MetadataProvider};
use waritsuke_core::{
    Color, Fill, FontData, FormulaContext, FormulaItem, FormulaLayout, FormulaProblem, Formulas, Rect, Scaled, Sp,
};

/// 数式の組み手。フォント一つにつき一つ作り、使い回す（フォントの表を読むのは作るときだけ）。
pub struct MathFont<'a> {
    font: formulary::MathFont<'a>,
    charmap: skrifa::charmap::Charmap<'a>,
}

impl<'a> MathFont<'a> {
    /// MATH テーブルのないフォントは [`Error::NoMathTable`]。
    pub fn new(data: &'a FontData) -> Result<MathFont<'a>, Error> {
        let font = formulary::MathFont::new(data.bytes(), data.index()).map_err(|e| match e {
            formulary::FontError::NoMathTable => Error::NoMathTable,
            formulary::FontError::Face(why) => Error::Font(why),
        })?;
        let face = FontRef::from_index(data.bytes(), data.index()).map_err(|e| Error::Font(e.to_string()))?;
        Ok(MathFont { font, charmap: face.charmap() })
    }

    /// `<math>` を根とする MathML を、字の大きさ `size` で組む。`display` は根の同名の属性に優先する。
    ///
    /// XML として読めなければ誤り。知らない要素と、フォントにない字は、残りを組んだうえで
    /// [`FormulaLayout::problems`] に入れる。
    pub fn layout(&self, mathml: &str, size: Sp, display: bool) -> Result<FormulaLayout, Error> {
        let mut root = formulary::parse(mathml).map_err(|e| Error::MathMl(e.to_string()))?;
        root.display = if display { DisplayMode::Block } else { DisplayMode::Inline };
        // formulary は 1 単位を CSS の px とみなして `pt`・`px` の長さを解く。1in = 72.27pt = 96px。
        let px = Sp::PT.0 as f64 * 72.27 / 96.0;
        let options = formulary::LayoutOptions { font_size: (size.0 as f64 / px) as f32 };
        let laid = formulary::layout(&root, &self.font, &options);
        let sp = |v: f32| Sp((f64::from(v) * px).round() as i64);
        let rect = |x, y, w, h| Rect { x: sp(x), y: sp(y), width: sp(w), height: sp(h) };
        let mut problems = self.problems(&root);
        if laid.items.iter().any(|i| matches!(i, formulary::Item::Glyph { mirrored: true, .. })) {
            problems.push(FormulaProblem::Mirrored);
        }
        let items = laid.items.iter().filter_map(|item| match *item {
            formulary::Item::Glyph { id, x, y, size, color, .. } => {
                Some(FormulaItem::Glyph { id: id.0, x: sp(x), y: sp(y), size: sp(size), fill: color.map(paint) })
            }
            formulary::Item::Rule { x, y, w, h, color } => {
                Some(FormulaItem::Rule { rect: rect(x, y, w, h), fill: color.map(paint) })
            }
            formulary::Item::Background { x, y, w, h, color } => {
                Some(FormulaItem::Rule { rect: rect(x, y, w, h), fill: Some(paint(color)) })
            }
            _ => None,
        });
        Ok(FormulaLayout {
            width: sp(laid.width),
            ascent: sp(laid.ascent),
            descent: sp(laid.descent),
            items: items.collect(),
            problems,
        })
    }

    fn problems(&self, root: &MathRoot) -> Vec<FormulaProblem> {
        let mut missing = BTreeSet::new();
        let mut check = |text: &str| {
            missing.extend(text.chars().filter(|&c| !is_invisible(c) && self.charmap.map(c).is_none()));
        };
        root.children.iter().for_each(|n| each_text(n, &mut check));
        let structure = root.warnings.iter().map(|w| match w {
            formulary::Warning::UnknownElement { element } => FormulaProblem::UnknownElement(element.clone()),
            formulary::Warning::InvalidStructure { element, detail } => {
                FormulaProblem::InvalidStructure { element: element.clone(), detail: detail.clone() }
            }
        });
        structure.chain(missing.into_iter().map(FormulaProblem::MissingGlyph)).collect()
    }
}

/// MathML の行中の式を指定されたフォントで組む。
pub struct MathMl;

impl Formulas for MathMl {
    fn layout(&self, source: &str, cx: &FormulaContext<'_>) -> Result<FormulaLayout, String> {
        MathFont::new(cx.font).and_then(|font| font.layout(source, cx.size, cx.display)).map_err(|e| e.to_string())
    }
}

/// 数式のフォントか MathML を読めない。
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

fn paint(c: formulary::Color) -> Fill {
    let unit = |v: u8| Scaled(i32::from(v) * Scaled::ONE.0 / 255);
    let mut fill = Fill::new(Color::Srgb { r: unit(c.r), g: unit(c.g), b: unit(c.b) });
    fill.alpha = unit(c.a);
    fill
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
