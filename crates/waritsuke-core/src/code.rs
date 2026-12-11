//! コードブロック（[`CodeBlock`]）：空白をそのまま残し、和文の組版の規則をかけずに組むブロック。
//!
//! 組版のエンジンは、コードブロックを元の行ごとの段落（[`ParagraphStyle::verbatim`] の段落）の引用にして組む。
//! 行番号は段落の先頭の字にし、折り返した続きの行は、その行の行頭の空白の幅だけ下げる。

use crate::doc::{Inline, InlineKind, InlineStyle, Paragraph, ParagraphStyle, Quote};
use crate::length::{Length, Scaled, Sp};
use crate::shape::{Flow, Fonts};

/// OpenType の機能の指定（`liga` を切る、`calt` を入れるなど）。整形はインライン要素ごとなので、機能は要素の境を
/// またがない（演算子の合字を使う所だけ別の要素にして `calt` を入れる、など）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(feature = "serde", feature = "cache"), derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub struct FontFeature {
    pub tag: [u8; 4],
    /// 0 は切る、1 は入れる（代替字形の番号を選ぶ機能では、その番号）。
    pub value: u32,
}

impl FontFeature {
    pub const fn new(tag: &[u8; 4], value: u32) -> FontFeature {
        FontFeature { tag: *tag, value }
    }
}

/// 空白をそのまま残して組む段落（[`ParagraphStyle::verbatim`]）の組み方。
///
/// 字間の空き（JLReq の表）・禁則・ぶら下げ・そろえの調整をせず、字はフォントの送りのまま並べる（和文の字は
/// `ja_width` で決める）。空白は詰めない。改行は字（書記素）の間ならどこでもよく、空白の後ろを先に選ぶ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct Verbatim {
    pub ja_width: JaWidth,
    /// 行長を超えたら折り返す。`false` なら折り返さず、行長を超えた字は版面の外に出る。
    pub wrap: bool,
}

impl Verbatim {
    pub fn new(ja_width: JaWidth, wrap: bool) -> Verbatim {
        Verbatim { ja_width, wrap }
    }
}

/// 空白を残して組む段落の、和文の字の送り。欧文の一字の送りは、欧文のフォントの空白の送り。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum JaWidth {
    /// 和文のフォントの送りのまま。
    #[default]
    Font,
    /// 欧文の一字の 2 倍（欧文：和文 = 1:2）。
    Double,
    /// 欧文の一字の 5/3 倍（欧文：和文 = 3:5）。
    FiveThirds,
}

impl JaWidth {
    /// 欧文の一字の送りが `column` のときの和文の字の送り（`None` はフォントの送り）。
    pub(crate) fn advance(self, column: Sp) -> Option<Sp> {
        match self {
            JaWidth::Font => None,
            JaWidth::Double => Some(column + column),
            JaWidth::FiveThirds => Some(Sp(column.0 * 5 / 3)),
        }
    }
}

/// コードブロック。元の行ごとに、色分けした字の要素を持つ。
///
/// 行は和文の組版の規則で組まない（[`Verbatim`]）。ブロックの全体は別行の引用と同じに、行送りの方向で前後の本文
/// との間に基本版面の行間を取り、後ろの本文を基本版面の行の位置に戻す。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct CodeBlock {
    pub lines: Vec<CodeLine>,
    /// 言語の名前（Markdown のフェンスの情報文字列と同じ流儀）。コアは解釈しない。
    pub lang: Option<String>,
    pub style: CodeStyle,
}

impl CodeBlock {
    pub fn new(lines: Vec<CodeLine>, lang: Option<String>, style: CodeStyle) -> CodeBlock {
        CodeBlock { lines, lang, style }
    }
}

/// コードブロックの元の一行。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct CodeLine {
    /// 字の要素（[`InlineKind::Text`] だけ。ほかの要素は組まない）。色分けの単位ごとに分け、字の色・太さ・
    /// OpenType の機能（[`InlineStyle::features`]）は要素の様式で指定する。タブ（`\t`）はタブの幅の位置まで空白に
    /// する。
    pub inlines: Vec<Inline>,
}

impl CodeLine {
    pub fn new(inlines: Vec<Inline>) -> CodeLine {
        CodeLine { inlines }
    }

    /// 一つの字の要素の行。
    pub fn text(text: impl Into<String>) -> CodeLine {
        CodeLine {
            inlines: vec![Inline {
                kind: InlineKind::Text(text.into()),
                source: Default::default(),
                style: Default::default(),
            }],
        }
    }
}

/// コードブロックの様式。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CodeStyle {
    /// 字のファミリー（要素の様式でファミリーを指定しなければ、これ）。等幅のフォントのファミリーを指定する。
    pub family: String,
    /// 字の大きさ（本文の字の大きさに対する比）。
    pub size: Scaled,
    /// 行の間（コードの字の大きさで解決する）。`None` は基本版面の行間を `size` の比で縮めたもの。
    pub leading: Option<Length>,
    /// タブの幅（欧文の字の数）。
    pub tab: u32,
    /// 行長を超えたら折り返す（続きの行は、その行の行頭の空白の幅だけ下げる）。
    pub wrap: bool,
    pub ja_width: JaWidth,
    /// 行番号を付けるなら最初の番号。
    pub line_numbers: Option<u32>,
    /// 行番号の様式（ファミリーを指定しなければ `family`）。
    pub number_style: InlineStyle,
    /// ブロックの背景のベタ塗り。行の並び全体を、版面の行長いっぱいに塗る。
    pub background: Option<crate::Fill>,
    /// 字の行の始まり・終わりの側の、背景の内側の空き（本文の字の大きさで解決する）。
    pub padding: Length,
    /// 元の行がこの数以下のブロックは、ページ・段で分けない。
    pub keep_lines: u32,
    /// 字の要素に先に当てる OpenType の機能（要素の [`InlineStyle::features`] が後で上書きする）。既定は合字と
    /// 文脈に応じた代替字形を切る（`liga`・`clig`・`dlig`・`calt` を 0）。
    pub features: Vec<FontFeature>,
}

impl Default for CodeStyle {
    fn default() -> CodeStyle {
        CodeStyle {
            family: String::new(),
            size: Scaled::ONE,
            leading: None,
            tab: 4,
            wrap: true,
            ja_width: JaWidth::Font,
            line_numbers: None,
            number_style: InlineStyle::default(),
            background: None,
            padding: Length::Zw(Scaled(65536 / 2)),
            keep_lines: 5,
            features: vec![
                FontFeature::new(b"liga", 0),
                FontFeature::new(b"clig", 0),
                FontFeature::new(b"dlig", 0),
                FontFeature::new(b"calt", 0),
            ],
        }
    }
}

/// 組版のエンジンが組むための、コードブロックの引用（元の行ごとの段落）。
pub(crate) fn quote(code: &CodeBlock, fonts: &Fonts<'_>) -> Quote {
    let st = &code.style;
    let size = if st.size.0 > 0 { st.size } else { Scaled::ONE };
    // 欧文の一字の送り（字の大きさ `one` のとき）。
    let probe = InlineStyle { family: st.family.clone(), ..InlineStyle::default() };
    let (_, latin, _) = fonts.select(&probe);
    let one = Sp(65536 * 1000);
    let column = fonts.advance(&fonts.shape(" ", Flow::Horizontal, false, latin), one);
    // 段落の字下げは本文の字の大きさで解決するので、コードの字の大きさの比を掛ける。
    let em = |cols: i64| {
        let k = i128::from(column.0) * i128::from(cols) * i128::from(size.0) / i128::from(one.0);
        Length::Em(Scaled(k as i32))
    };
    let ja_cols = |c: char| -> i64 { if crate::jlreq::classify(c).is_western() { 1 } else { 2 } };
    let digits = st.line_numbers.map(|first| (first as usize + code.lines.len().max(1) - 1).to_string().len());
    let verbatim = Verbatim { ja_width: st.ja_width, wrap: st.wrap };
    let paragraphs = code
        .lines
        .iter()
        .enumerate()
        .map(|(k, line)| {
            let mut inlines = Vec::with_capacity(line.inlines.len() + 1);
            let mut label_cols = 0;
            if let (Some(first), Some(w)) = (st.line_numbers, digits) {
                let mut style = st.number_style.clone();
                if style.family.is_empty() {
                    style.family = st.family.clone();
                }
                style.features.splice(0..0, st.features.iter().copied());
                let text = format!("{:>w$} ", first as usize + k);
                label_cols = text.chars().count() as i64;
                inlines.push(Inline { kind: InlineKind::Text(text), source: Default::default(), style });
            }
            // 列の位置（タブの展開）と、行頭の空白の列の数。
            let mut col: i64 = 0;
            let mut lead: Option<i64> = None;
            for x in &line.inlines {
                let InlineKind::Text(t) = &x.kind else { continue };
                let mut out = String::with_capacity(t.len());
                for c in t.chars() {
                    if c == '\t' {
                        let tab = i64::from(st.tab.max(1));
                        let n = tab - col % tab;
                        out.extend(std::iter::repeat_n(' ', n as usize));
                        col += n;
                    } else {
                        if lead.is_none() && c != ' ' {
                            lead = Some(col);
                        }
                        out.push(c);
                        col += ja_cols(c);
                    }
                }
                let mut style = x.style.clone();
                if style.family.is_empty() {
                    style.family = st.family.clone();
                }
                style.features.splice(0..0, st.features.iter().copied());
                inlines.push(Inline { kind: InlineKind::Text(out), source: x.source, style });
            }
            // 字のない行（空行）も、コードの一行分を取る：空白を一つ置く（空の段落は行を作らない）。
            if col == 0 && label_cols == 0 {
                let mut style = InlineStyle { family: st.family.clone(), ..InlineStyle::default() };
                style.features.splice(0..0, st.features.iter().copied());
                inlines.push(Inline { kind: InlineKind::Text(" ".into()), source: Default::default(), style });
            }
            let hang = label_cols + if st.wrap { lead.unwrap_or(0) } else { 0 };
            Paragraph {
                inlines,
                style: ParagraphStyle {
                    align: crate::Align::Start,
                    start_indent: em(hang),
                    end_indent: Length::Abs(Sp::ZERO),
                    first_indent: Some(em(-hang)),
                    verbatim: Some(verbatim),
                },
                tabs: Vec::new(),
                spans: Vec::new(),
            }
        })
        .collect();
    Quote {
        size,
        leading: st.leading,
        start_indent: st.padding,
        end_indent: st.padding,
        ..Quote::of_paragraphs(paragraphs)
    }
}
