//! 手書きの参考文献（`\begin{thebibliography}`・`\bibitem`・`\cite`）。BibTeX を使わない LaTeX と同じに、
//! 文献の一覧は原稿に書き、引用は鍵で引く。
//!
//! 引用は文献の一覧より前にも書けるので、本文を読む前に原稿の全体から `\bibitem` を拾っておく（[`Bib::scan`]）。
//! 番号順（`style=number`）の文献は「[1]」の形で、著者・年（`style=author`）の文献は「（山田 2020）」の形で引く。

use std::collections::HashMap;

use waritsuke_core::{Inline, InlineKind, LabelAlign, LabelContent, LabelPart, Length, ListLabel, Scaled, TcyPart};

use super::{Builder, ParseError, Scanner, read_arg, read_option, span};
use crate::list::{ListLevel, add_lengths};

/// 原稿の中の文献（鍵ごと）。
#[derive(Debug, Default)]
pub(super) struct Bib {
    entries: HashMap<String, Entry>,
    /// 番号順の文献の数（番号の欄の幅を決める）。
    numbered: u32,
}

#[derive(Debug)]
struct Entry {
    /// 引用と一覧に出す文字列：番号順なら番号（`\bibitem[…]` があればそれ）、著者・年なら `\bibitem[…]` の中身。
    shown: String,
    author: bool,
}

/// 文献の一覧の組み方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// 番号順：「[1]」のラベルを行頭に置き、中身を下げる。
    Number,
    /// 著者・年：ラベルを置かず、二行目からを 1 字下げる（ぶら下げ）。
    Author,
}

/// 開いている文献の一覧。
#[derive(Debug)]
pub(super) struct OpenBib {
    style: Style,
    width: Length,
    gap: Length,
    pub at: usize,
    pub end: usize,
}

const BEGIN: &str = "\\begin{thebibliography}";
const END: &str = "\\end{thebibliography}";

impl Bib {
    /// `src[start..]` の `\begin{thebibliography}`・`\end{thebibliography}` の中の `\bibitem` を拾う（コードブロック
    /// の中は読まない）。書き方の誤りは本文を読むときに報告するので、ここでは読めたものだけを拾う。
    pub fn scan(src: &str, start: usize) -> Bib {
        let mut bib = Bib::default();
        let mut style = None;
        let mut sc = Scanner { src, pos: start };
        while let Some(off) = src[sc.pos..].find('\\') {
            sc.pos += off;
            let rest = &src[sc.pos..];
            if rest.starts_with("\\\\") {
                sc.pos += 2;
            } else if rest.starts_with(super::table::CODE_BEGIN) {
                sc.pos = src[sc.pos..]
                    .find(super::table::CODE_END)
                    .map_or(src.len(), |n| sc.pos + n + super::table::CODE_END.len());
            } else if rest.starts_with(BEGIN) {
                sc.pos += BEGIN.len();
                let opts = read_option(&mut sc).ok().flatten().unwrap_or_default();
                style = Some(options(&opts).map_or(Style::Number, |o| o.0));
            } else if rest.starts_with(END) {
                (sc.pos, style) = (sc.pos + END.len(), None);
            } else if let Some(style) = style
                && rest.starts_with("\\bibitem")
                && !rest["\\bibitem".len()..].starts_with(|c: char| c.is_ascii_alphabetic())
            {
                sc.pos += "\\bibitem".len();
                let label = read_option(&mut sc).ok().flatten();
                let Ok(key) = read_arg(&mut sc, false).map(|a| a.pieces.concat().trim().to_owned()) else { continue };
                if bib.entries.contains_key(&key) {
                    continue;
                }
                let shown = match style {
                    Style::Number => {
                        bib.numbered += 1;
                        label.unwrap_or_else(|| bib.numbered.to_string())
                    }
                    Style::Author => label.unwrap_or_default(),
                };
                bib.entries.insert(key, Entry { shown, author: style == Style::Author });
            } else {
                sc.pos += 1;
            }
        }
        bib
    }
}

/// `\begin{thebibliography}[style=number, width=…, gap=0.5zw]` の選択肢：組み方と、番号の欄の幅（`None` は番号の
/// 桁数から決める）と、欄と中身の間。
fn options(arg: &str) -> Result<(Style, Option<Length>, Length), String> {
    let (mut style, mut width, mut gap) = (Style::Number, None, Length::Zw(Scaled(32768)));
    let mut seen = Vec::new();
    for item in crate::object::split_items(arg) {
        let Some((k, v)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (k, v) = (k.trim(), v.trim());
        if seen.contains(&k) {
            return Err(format!("`{k}` が二度指定された"));
        }
        seen.push(k);
        match k {
            "style" => {
                style = match v {
                    "number" => Style::Number,
                    "author" => Style::Author,
                    _ => return Err(format!("`style` は `number`・`author`：`{v}`")),
                }
            }
            "width" => width = Some(crate::dimen::parse_length(v)?),
            "gap" => gap = crate::dimen::parse_length(v)?,
            _ => return Err(format!("`thebibliography` の知らないキー：`{k}`")),
        }
    }
    Ok((style, width, gap))
}

/// `\begin{thebibliography}[…]`・`\end{thebibliography}`。
pub(super) fn environment(sc: &mut Scanner<'_>, b: &mut Builder, end: bool, at: usize) -> Result<(), ParseError> {
    if end {
        if b.bibliography.take().is_none() {
            return Err(ParseError::new(
                at,
                sc.pos,
                "`\\end{thebibliography}` に対応する `\\begin{thebibliography}` がない",
            ));
        }
        b.end_paragraph();
        b.lists.pop();
        b.pending_label = None;
        return Ok(());
    }
    let opts = read_option(sc)?.unwrap_or_default();
    if b.quote.is_some() || b.in_note || b.title_page.is_some() || b.theorem.is_some() || b.bibliography.is_some() {
        return Err(ParseError::new(at, sc.pos, "文献の一覧は引用・注・扉・定理・文献の一覧の中に置けない"));
    }
    if !b.lists.is_empty() {
        return Err(ParseError::new(at, sc.pos, "文献の一覧は箇条書きの中に置けない"));
    }
    let err = |m: String| ParseError::new(at, sc.pos, m);
    let (style, width, gap) = options(&opts).map_err(err)?;
    b.end_paragraph();
    // 番号の欄：「[」「]」と数字を半角（二分）として、桁数に半角一つの余裕を足す。
    let digits = b.bib.numbered.max(1).to_string().len() as i32;
    let width = width.unwrap_or(Length::Zw(Scaled((digits + 3) * 32768)));
    if style == Style::Number {
        // 箇条書きと同じに、ラベルの欄の分だけ中身を下げる。
        let outer = Length::default();
        let mut level = ListLevel::parse("enumerate", "", outer, span(at, sc.pos)).map_err(err)?;
        level.total = add_lengths(width, gap).map_err(err)?;
        b.lists.push(level);
    }
    b.bibliography = Some(OpenBib { style, width, gap, at, end: sc.pos });
    Ok(())
}

/// `\bibitem[ラベル]{鍵}`：次の文献の始まり。
pub(super) fn bibitem(sc: &mut Scanner<'_>, b: &mut Builder, at: usize) -> Result<(), ParseError> {
    let label = read_option(sc)?;
    let key = read_arg(sc, false)?.pieces.concat().trim().to_owned();
    let Some(open) = &b.bibliography else {
        return Err(ParseError::new(at, sc.pos, "`\\bibitem` は `thebibliography` の中に書く"));
    };
    if key.is_empty() {
        return Err(ParseError::new(at, sc.pos, "文献の鍵が空"));
    }
    if open.style == Style::Author && label.as_deref().is_none_or(|l| l.trim().is_empty()) {
        return Err(ParseError::new(at, sc.pos, "著者・年の文献には `\\bibitem[著者 年]{鍵}` で引用の形を書く"));
    }
    if !b.bib_seen.insert(key.clone()) {
        return Err(ParseError::new(at, sc.pos, format!("文献の鍵 `{key}` が二度ある")));
    }
    let (style, width, gap) = (open.style, open.width, open.gap);
    let shown = b.bib.entries.get(&key).map(|e| e.shown.clone()).unwrap_or_default();
    b.end_paragraph();
    match style {
        Style::Number => {
            let content = LabelContent::Text(vec![LabelPart::Plain(TcyPart::Text(format!("[{shown}]")))]);
            let label = ListLabel { content, width, gap, align: LabelAlign::End };
            b.pending_label = Some(Inline::new(InlineKind::ListLabel(label), span(at, sc.pos)));
        }
        Style::Author => {
            // ぶら下げ：二行目から 1 字下げる。
            let arg = "start=1zw, first=-1zw".to_owned();
            let style = super::paragraph_style(&arg, waritsuke_core::ParagraphStyle::default())
                .map_err(|m| ParseError::new(at, sc.pos, m))?;
            b.style = Some((style, arg));
        }
    }
    Ok(())
}

/// `\cite[注記]{鍵,鍵}`：番号順の文献は「[1, 2]」、著者・年の文献だけなら「（山田 2020；佐藤 2019）」。注記は
/// 最後に「, 注記」で足す。
pub(super) fn cite(sc: &mut Scanner<'_>, b: &mut Builder, at: usize) -> Result<(), ParseError> {
    let note = read_option(sc)?;
    let keys = read_arg(sc, false)?.pieces.concat();
    let mut entries = Vec::new();
    for key in keys.split(',').map(str::trim) {
        let Some(e) = b.bib.entries.get(key) else {
            return Err(ParseError::new(at, sc.pos, format!("文献の鍵 `{key}` が `\\bibitem` にない")));
        };
        entries.push(e);
    }
    let author = entries.iter().all(|e| e.author);
    let (open, sep, close) = if author { ("（", "；", "）") } else { ("[", ", ", "]") };
    let body = entries.iter().map(|e| e.shown.as_str()).collect::<Vec<_>>().join(sep);
    let note = note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    let shown = match &note {
        Some(n) => format!("{open}{body}, {n}{close}"),
        None => format!("{open}{body}{close}"),
    };
    let (first, last) = (shown.chars().next(), shown.chars().last());
    b.push_inline(InlineKind::Text(shown), span(at, sc.pos), first, last);
    Ok(())
}
