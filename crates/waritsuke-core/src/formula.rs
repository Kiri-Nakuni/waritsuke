use crate::{Fill, FontData, Rect, Sp};

/// 数式。中身はコアが解釈しない。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Formula {
    /// 組み手に渡す式（`waritsuke-math` では MathML）。
    pub source: String,
    /// 代替テキスト。組み手がないとき・組めないときは、これを字として組む。
    pub alt: String,
    /// 別行の式と同じ大きさで組むか（和の上下の添え字など）。
    pub display: bool,
    /// 本文・引用でこの式を含む行の行取り。省けば一行。
    pub lines: Option<u32>,
}

/// 数式を組む。
pub trait Formulas {
    /// 式を一つの箱に組む。
    fn layout(&self, source: &str, cx: &FormulaContext<'_>) -> Result<FormulaLayout, String>;
    /// 組み方が変わるときは段落のキャッシュのために値を変える。
    fn revision(&self) -> u64 {
        0
    }
}

/// 式を組む条件。
#[non_exhaustive]
pub struct FormulaContext<'a> {
    pub size: Sp,
    pub display: bool,
    pub font: &'a FontData,
}

impl<'a> FormulaContext<'a> {
    /// 欧文の大きさ、別行の式の大きさを使うか、数式のフォントを指定する。
    pub fn new(size: Sp, display: bool, font: &'a FontData) -> Self {
        Self { size, display, font }
    }
}

/// 左端の基準線を原点とし、右・下を正とする。基準線の上と下の寸法はともに正。要素は描く順。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct FormulaLayout {
    pub width: Sp,
    pub ascent: Sp,
    pub descent: Sp,
    pub items: Vec<FormulaItem>,
    pub problems: Vec<FormulaProblem>,
}

/// 式の字形か罫。塗りがなければ式のインライン要素の字の色を使う。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub enum FormulaItem {
    Glyph { id: u16, x: Sp, y: Sp, size: Sp, fill: Option<Fill> },
    Rule { rect: Rect, fill: Option<Fill> },
}

/// 式を組めたが問題があった。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
#[non_exhaustive]
pub enum FormulaProblem {
    MissingGlyph(char),
    UnknownElement(String),
    InvalidStructure { element: String, detail: String },
    Mirrored,
}
