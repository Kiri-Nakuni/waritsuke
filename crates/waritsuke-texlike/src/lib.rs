//! Waritsuke のテスト用の記法の解析器。
//!
//! 原稿は、先頭のフロントマター（文書ごとの設定）と本文からなる。記法は `front` と `body` の
//! モジュールの説明を見よ。解析の結果は [`waritsuke_core::Document`] にする。
//!
//! ```text
//! ---
//! direction = tate
//! fontsize = 13Q
//! chars = 40
//! baselineskip = 22H
//! mode = unpaged
//! jafont = "fonts/ja.otf"
//! font = "TeX Gyre Termes"
//! fallback = "Noto Sans Symbols 2"
//! face = sans latin bold "Noto Sans"
//! ---
//! \ruby{山茶花}{さざんか}の\ruby{親子}{おや|こ}。
//! ```

#![forbid(unsafe_code)]

mod body;
mod color;
mod dimen;
mod font_index;
mod fonts;
mod front;
mod heading;
mod list;
mod object;
mod style;

use std::fmt;

use waritsuke_core::{Block, Document, FontData, FontRule, FontSet, PageSpec, Settings, SourceSpan, StyledFont};

pub use fonts::{FontError, FontSpec, SystemFonts};

use front::FrontMatter;

/// 解析の誤り。`span` は原稿のバイトの範囲。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub span: SourceSpan,
    pub message: String,
}

impl ParseError {
    fn new(start: usize, end: usize, message: impl Into<String>) -> ParseError {
        ParseError { span: SourceSpan { start: start as u32, end: end as u32 }, message: message.into() }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}: {}", self.span.start, self.span.end, self.message)
    }
}

impl std::error::Error for ParseError {}

/// 解析した原稿。フォントはまだ読み込んでいない。
#[derive(Debug)]
pub struct Manuscript {
    front: FrontMatter,
    blocks: Vec<Block>,
    counters: Vec<waritsuke_core::CounterDef>,
    spans: Vec<waritsuke_core::BlockSpan>,
}

/// 原稿を解析する。誤りがあれば、見つかったものをすべて返す。
///
/// フロントマターに誤りがあれば、本文は読まない。
pub fn parse(src: &str) -> Result<Manuscript, Vec<ParseError>> {
    let (front, body_start) = front::parse(src)?;
    let mut errors = Vec::new();
    let body = body::parse(src, body_start, &front.body, &mut errors);
    if errors.is_empty() {
        Ok(Manuscript { front, blocks: body.blocks, counters: body.counters, spans: body.spans })
    } else {
        Err(errors)
    }
}

/// 文書の言語（フロントマターの `lang`）。組版の規則は変えない。PDF の文書の言語（`/Lang`）など、組版の外で使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ja,
    En,
}

impl Manuscript {
    /// 文書の言語。
    pub fn lang(&self) -> Lang {
        self.front.lang
    }
    /// フォントを読み込んで文書にする。`load` はフロントマターに書かれたフォントの指定（`jafont`、`font`、`mathfont`、
    /// `override`、`fallback`、`face`）を受け取り、フォントを返す。パスの解決（原稿の位置からの相対パス など）と名前の
    /// 検索は `load` の責務（ふつうは [`SystemFonts::load`]）。
    pub fn into_document<E>(self, mut load: impl FnMut(&FontSpec) -> Result<FontData, E>) -> Result<Document, E> {
        let f = self.front;
        let mut rules = |specs: Vec<fonts::RuleSpec>| -> Result<Vec<FontRule>, E> {
            specs.into_iter().map(|r| Ok(FontRule { font: load(&r.font)?, chars: r.chars })).collect()
        };
        let (overrides, fallback) = (rules(f.overrides)?, rules(f.fallback)?);
        let faces = f
            .faces
            .into_iter()
            .map(|s| {
                let font = load(&s.font)?;
                Ok(StyledFont {
                    family: s.family,
                    weight: s.weight,
                    width: s.width,
                    shape: s.shape,
                    script: s.script,
                    font,
                })
            })
            .collect::<Result<_, E>>()?;
        let fonts = FontSet {
            math: f.math_font.as_ref().map(&mut load).transpose()?,
            ja: load(&f.ja_font)?,
            latin: load(&f.latin_font)?,
            overrides,
            fallback,
            faces,
            links: f.links,
        };
        let page = PageSpec {
            mode: f.mode,
            chars_per_line: f.chars_per_line,
            line_spacing: f.line_spacing,
            color: f.page_color.map(waritsuke_core::Fill::new),
        };
        let mut settings = Settings::new(fonts, f.direction, page);
        settings.font_size = f.font_size;
        settings.ja_font_scale = f.ja_font_scale;
        settings.rules = f.rules;
        settings.focus_breaking = f.focus_breaking;
        settings.notes = f.notes;
        Ok(Document {
            settings,
            blocks: self.blocks,
            counters: self.counters,
            spans: self.spans,
            script_lang: f.script_lang,
        })
    }
}
