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
//! font = "fonts/latin.otf"
//! ---
//! \ruby{山茶花}{さざんか}の\ruby{親子}{おや|こ}。
//! ```

#![forbid(unsafe_code)]

mod body;
mod dimen;
mod front;

use std::fmt;

use waritsuke_core::{Block, Document, FontData, FontSet, PageSpec, Settings, SourceSpan};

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
}

/// 原稿を解析する。誤りがあれば、見つかったものをすべて返す。
///
/// フロントマターに誤りがあれば、本文は読まない。
pub fn parse(src: &str) -> Result<Manuscript, Vec<ParseError>> {
    let (front, body_start) = front::parse(src)?;
    let mut errors = Vec::new();
    let blocks = body::parse(src, body_start, front.direction, &mut errors);
    if errors.is_empty() { Ok(Manuscript { front, blocks }) } else { Err(errors) }
}

impl Manuscript {
    /// フォントを読み込んで文書にする。`load` はフロントマターに書かれたパス（`jafont`、`font`）を受け取り、
    /// フォントのファイルの中身を返す。パスの解決（原稿の位置からの相対パス など）は `load` の責務。
    pub fn into_document<E>(self, mut load: impl FnMut(&str) -> Result<Vec<u8>, E>) -> Result<Document, E> {
        let f = self.front;
        let fonts = FontSet { ja: FontData::new(load(&f.ja_font)?), latin: FontData::new(load(&f.latin_font)?) };
        let settings = Settings {
            lang: f.lang,
            direction: f.direction,
            fonts,
            font_size: f.font_size,
            ja_font_scale: f.ja_font_scale,
            page: PageSpec { mode: f.mode, chars_per_line: f.chars_per_line, line_spacing: f.line_spacing },
            rules: f.rules,
        };
        Ok(Document { settings, blocks: self.blocks })
    }
}
