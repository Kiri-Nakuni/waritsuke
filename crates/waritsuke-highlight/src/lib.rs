//! 構文の色分けからコードブロック（[`waritsuke_core::CodeBlock`]）を作る。
//!
//! 色分けをする側（[`Highlighter`]）は、元の文字列の範囲ごとに捕捉の名前（`keyword`、`operator`、
//! `string.special` など、Tree-sitter の名前の流儀）を返す。[`Theme`] が名前を字の様式（色・太さ・字形・OpenType の
//! 機能）にし、[`code_block`] が行と色分けの単位ごとの字の要素に分ける。コアは色分けを知らない。
//!
//! 演算子の合字（`->`・`!=` など）は、コードブロックの既定では切ってある（[`waritsuke_core::CodeStyle::features`]）。
//! 使うなら、`operator` の様式の `features` に `calt`（フォントによっては `liga`）を入れる。整形は要素ごとなので、
//! 合字は演算子の範囲の中だけでできる。
//!
//! feature `tree-sitter` で、Tree-sitter で色分けする [`TreeSitter`] を使える。

#![forbid(unsafe_code)]

use std::ops::Range;

use waritsuke_core::{
    CodeBlock, CodeLine, CodeStyle, Fill, FontFeature, FontShape, FontWeight, Inline, InlineKind, InlineStyle,
};

#[cfg(feature = "tree-sitter")]
mod tree_sitter;
#[cfg(feature = "tree-sitter")]
pub use tree_sitter::TreeSitter;

/// 色分けの一つ：元の文字列のバイトの範囲と、捕捉の名前。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub range: Range<usize>,
    pub name: String,
}

/// 構文の色分けをするもの。範囲は入れ子でよい（内側の範囲が勝つ）。交差する範囲は、後ろから始まる範囲が勝つ。
pub trait Highlighter {
    /// 言語 `lang` の元の文字列 `source` の色分け。知らない言語なら空。
    fn highlight(&self, lang: &str, source: &str) -> Vec<Highlight>;
}

/// 捕捉の名前に当てる字の様式（指定したものだけを変える）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fill: Option<Fill>,
    pub background: Option<Fill>,
    pub weight: Option<FontWeight>,
    pub shape: Option<FontShape>,
    /// コードブロックの既定（[`CodeStyle::features`]）の後に当てる OpenType の機能。
    pub features: Vec<FontFeature>,
}

impl Style {
    fn apply(&self, s: &mut InlineStyle) {
        if let Some(f) = &self.fill {
            s.fill = Some(f.clone());
        }
        if let Some(b) = &self.background {
            s.background = Some(b.clone());
        }
        if let Some(w) = self.weight {
            s.weight = w;
        }
        if let Some(sh) = self.shape {
            s.shape = sh;
        }
        s.features.extend(self.features.iter().copied());
    }
}

/// 捕捉の名前から字の様式への表。名前は、点で区切った長いものから順に引く（`keyword.function` がなければ
/// `keyword`）。
#[derive(Clone, Debug, Default)]
pub struct Theme {
    styles: Vec<(String, Style)>,
}

impl Theme {
    pub fn new() -> Theme {
        Theme::default()
    }

    /// 名前 `name` の様式を決める（前の指定を置き換える）。
    pub fn set(&mut self, name: impl Into<String>, style: Style) -> &mut Theme {
        let name = name.into();
        match self.styles.iter_mut().find(|(n, _)| *n == name) {
            Some(e) => e.1 = style,
            None => self.styles.push((name, style)),
        }
        self
    }

    /// 名前 `name` の様式（点で区切った前の部分へさかのぼる）。
    pub fn get(&self, name: &str) -> Option<&Style> {
        let mut key = name;
        loop {
            if let Some((_, s)) = self.styles.iter().find(|(n, _)| n == key) {
                return Some(s);
            }
            key = &key[..key.rfind('.')?];
        }
    }
}

/// 元の文字列 `source` を行に分け、色分けの単位ごとの字の要素にしてコードブロックを作る。行の区切りは `\n`
/// （前の `\r` は除く）。`highlighter` がなければ色分けしない。
pub fn code_block(
    source: &str,
    lang: Option<&str>,
    highlighter: Option<&dyn Highlighter>,
    theme: &Theme,
    style: CodeStyle,
) -> CodeBlock {
    let highlights = match (lang, highlighter) {
        (Some(l), Some(h)) => h.highlight(l, source),
        _ => Vec::new(),
    };
    // バイトごとの、一番内側の色分け（`highlights` の番号）。
    let mut owner: Vec<Option<usize>> = vec![None; source.len()];
    let mut order: Vec<usize> = (0..highlights.len()).collect();
    // 外の範囲から先に塗り、内の範囲で塗り直す（始まりの順、同じなら長い順）。
    order.sort_by_key(|&k| (highlights[k].range.start, std::cmp::Reverse(highlights[k].range.end)));
    for k in order {
        let r = &highlights[k].range;
        let r = r.start.min(source.len())..r.end.min(source.len());
        owner[r].fill(Some(k));
    }
    let mut lines = Vec::new();
    let mut at = 0;
    for raw in source.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut inlines = Vec::new();
        let mut start = 0;
        let style_of = |k: Option<usize>| {
            let mut s = InlineStyle::default();
            if let Some(st) = k.and_then(|k| theme.get(&highlights[k].name)) {
                st.apply(&mut s);
            }
            s
        };
        for (i, _) in line.char_indices().skip(1) {
            if owner[at + i] != owner[at + start] {
                inlines.push(text(&line[start..i], style_of(owner[at + start])));
                start = i;
            }
        }
        if start < line.len() {
            inlines.push(text(&line[start..], style_of(owner[at + start])));
        }
        lines.push(CodeLine::new(inlines));
        at += raw.len() + 1;
    }
    // 末尾の改行の後ろの空の行は行にしない。
    if source.ends_with('\n') {
        lines.pop();
    }
    CodeBlock::new(lines, lang.map(str::to_owned), style)
}

fn text(t: &str, style: InlineStyle) -> Inline {
    Inline { kind: InlineKind::Text(t.to_owned()), source: Default::default(), style }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Words;

    impl Highlighter for Words {
        fn highlight(&self, _: &str, source: &str) -> Vec<Highlight> {
            let mut out = Vec::new();
            for (i, _) in source.match_indices("fn") {
                out.push(Highlight { range: i..i + 2, name: "keyword.function".into() });
            }
            for (i, _) in source.match_indices("->") {
                out.push(Highlight { range: i..i + 2, name: "operator".into() });
            }
            out
        }
    }

    #[test]
    fn splits_by_highlight_and_line() {
        let mut theme = Theme::new();
        theme.set("keyword", Style { weight: Some(FontWeight::BOLD), ..Style::default() });
        theme.set("operator", Style { features: vec![FontFeature::new(b"calt", 1)], ..Style::default() });
        let b = code_block("fn f() -> u8 {\r\n}\n", Some("rust"), Some(&Words), &theme, CodeStyle::default());
        assert_eq!(b.lines.len(), 2);
        let parts: Vec<(&str, bool, bool)> = b.lines[0]
            .inlines
            .iter()
            .map(|i| {
                let InlineKind::Text(t) = &i.kind else { panic!() };
                (
                    t.as_str(),
                    i.style.weight == FontWeight::BOLD,
                    i.style.features.contains(&FontFeature::new(b"calt", 1)),
                )
            })
            .collect();
        assert_eq!(parts, [("fn", true, false), (" f() ", false, false), ("->", false, true), (" u8 {", false, false)]);
        assert_eq!(b.lang.as_deref(), Some("rust"));
    }
}
