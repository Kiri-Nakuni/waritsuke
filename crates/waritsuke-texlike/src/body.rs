//! 本文の解析。
//!
//! - 空行（空白だけの行を含む）で段落を区切る。
//! - 空白と改行は、両側の字がともに欧文のときだけ一つの空白にし、それ以外（和文と和文、和文と欧文）では
//!   無視する。和欧間の空きは組版の側が決める。全角の空白（U+3000）は空白ではなく字として扱う。
//! - 命令：`\ruby{親}{ルビ}`（位置の指定は `\ruby[kata]{親}{ルビ}`・`\ruby[naka]{…}{…}`）、`\tatechuyoko{中身}`（中に `\ruby` を書ける）、`\kern{長さ}`、`\ `（強制空白）。
//!   ルビの区切りは `|`（モノルビ）と `/`（熟語ルビ）。区切りがなければグループルビ。
//! - 命令：`\kenten{文字}`（記号の指定は `\kenten[•]{文字}`）、`\jidori{長さ}{文字}`、`\para{align=center, …}`
//!   （その段落の整形。段落の中のどこに書いてもよいが、一つの段落に一度だけ）。
//! - 命令：`\heading{level=1, lines=5, size=1.5}`（その段落を別行見出しにする。キーはどれも省ける）、
//!   `\sup{親}{上付き}`・`\sub{親}{下付き}`・`\subsup{親}{下付き}{上付き}`（添え字）。
//! - 命令：`\par`（段落を終える。空行と同じ。段落のないところでは空き行一行）、`\blankline`・`\blankline[n]`（空き行）、`\newline`（強制改行）、`\noindent`（その段落の先頭行を字下げしない）。
//! - 環境：`\begin{quote}[size=0.8, leading=0.5zw, start=2zw, end=0zw]` 〜 `\end{quote}`（別行の引用。中は段落だけ）。
//! - 命令：`\footnote{中身}`・`\endnote{中身}`・`\sidenote{中身}`・`\headnote{中身}`（注。中身は本文と同じに書け、空行で段落を分ける。
//!   注の中に注は書けない）、`\endnotes`（ここに後注を置く）。
//! - 命令：`\textstyle{family=sans, weight=bold, shape=italic, size=1.2, raise=0.2zw}{中身}`（書体。キーはどれも
//!   省ける）、`\textbf`・`\textmd`・`\textit`・`\textsl`・`\textup`・`\textrm`・`\textsf`・`\texttt`（`{中身}` だけを
//!   取る略記。`\textsf` はファミリー `sans`、`\texttt` は `mono`、`\textgt` は `gothic`、`\textmc` は主のファミリー）、
//!   `\raise{長さ}{中身}`（`raise=長さ` の略記）。中身は本文と同じに書け、入れ子にできる。
//! - 添え字：`a^2`・`a_i`（直前の字が親文字）、`a^1_2`（上下に重ねる）、`a^1{}_2`（空の `{}` で区切って横に
//!   並べる）、`^^1__2x`（x の前に付ける）、`{xy}^2`（`{}` でまとめた親文字）。添え字は一字か `{…}`。
//! - エスケープ：`\{`、`\}`、`\|`、`\/`、`\\`、`\^`、`\_`。
//! - 命令の引数の中に命令や `{` は書けない（入れ子は禁止）。例外は縦中横の中の `\ruby`。

use unicode_segmentation::UnicodeSegmentation;
use waritsuke_core::{
    Align, Block, Direction, FontShape, FontWeight, FontWidth, Heading, HeadingSpan, Inline, InlineKind, InlineStyle,
    Length, Note, NoteKind, PageBreak, Paragraph, ParagraphStyle, Quote, Ruby, RubyKind, RubyPair, RubyPosition,
    Scaled, ScriptColumn, Scripts, SourceSpan, Sp, TcyPart,
};

use crate::ParseError;
use crate::dimen::{parse_length, parse_scaled};

/// 本文（`src[start..]`）を読む。誤りは `errors` に足し、誤りのあった命令は読み飛ばして続ける。
pub(crate) fn parse(src: &str, start: usize, direction: Direction, errors: &mut Vec<ParseError>) -> Vec<Block> {
    let mut sc = Scanner { src, pos: start };
    let mut b = Builder { direction: Some(direction), ..Builder::default() };
    run(&mut sc, &mut b, errors);
    b.end_paragraph();
    if let Some((_, at, end)) = &b.quote {
        errors.push(ParseError::new(*at, *end, "`\\begin{quote}` に対応する `\\end{quote}` がない"));
        b.end_quote();
    }
    b.blocks
}

/// `sc` の末尾まで読んで `b` に足す。
fn run(sc: &mut Scanner<'_>, b: &mut Builder, errors: &mut Vec<ParseError>) {
    while let Some(c) = sc.peek() {
        let at = sc.pos;
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                let mut newlines = 0;
                while let Some(w @ (' ' | '\t' | '\r' | '\n')) = sc.peek() {
                    newlines += usize::from(w == '\n');
                    sc.bump();
                }
                if newlines >= 2 {
                    b.end_paragraph();
                } else {
                    b.whitespace(at, sc.pos);
                }
            }
            '\\' => {
                if let Err(e) = command(sc, b, errors) {
                    errors.push(e);
                }
            }
            '^' | '_' => {
                if let Err(e) = scripts(sc, b) {
                    errors.push(e);
                    // 誤りでも先へ進める（同じ所を読み続けない）。
                    if sc.pos == at {
                        sc.bump();
                    }
                }
            }
            // `{…}` の後ろに添え字があれば、その中身を親文字にする。
            '{' if group_base(sc).is_some() => {
                if let Err(e) = scripts(sc, b) {
                    errors.push(e);
                }
            }
            '{' | '}' => {
                sc.bump();
                errors.push(ParseError::new(at, sc.pos, format!("`{c}` は `\\{c}` と書く")));
            }
            _ => {
                sc.bump();
                b.push_char(c, at, sc.pos);
            }
        }
    }
}

/// バイト位置つきの字の読み取り。
struct Scanner<'a> {
    src: &'a str,
    pos: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
}

/// `\` から始まるものを一つ読む。
fn command(sc: &mut Scanner<'_>, b: &mut Builder, errors: &mut Vec<ParseError>) -> Result<(), ParseError> {
    let at = sc.pos;
    sc.bump(); // `\`
    let Some(c) = sc.bump() else {
        return Err(ParseError::new(at, sc.pos, "原稿の末尾に `\\` だけがある"));
    };
    if is_escapable(c) {
        b.push_char(c, at, sc.pos);
        return Ok(());
    }
    if c == ' ' {
        b.push_inline(InlineKind::Space, span(at, sc.pos), None, None);
        return Ok(());
    }
    if !c.is_ascii_alphabetic() {
        return Err(ParseError::new(at, sc.pos, format!("知らないエスケープ：`\\{c}`")));
    }
    while sc.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
        sc.bump();
    }
    let name = &sc.src[at + 1..sc.pos];
    match name {
        "ruby" => {
            let (kind, base_text) = ruby_args(sc, at)?;
            b.push_inline(InlineKind::Ruby(kind), span(at, sc.pos), base_text.chars().next(), base_text.chars().last());
            Ok(())
        }
        "tatechuyoko" => {
            let parts = tcy_arg(sc)?;
            let text: String = parts
                .iter()
                .map(|p| match p {
                    TcyPart::Text(t) => t.clone(),
                    TcyPart::Ruby(r) => match &r.kind {
                        RubyKind::Group { base, .. } => base.clone(),
                        RubyKind::Mono(v) | RubyKind::Jukugo(v) => v.iter().map(|p| p.base.as_str()).collect(),
                    },
                })
                .collect();
            if text.is_empty() {
                return Err(ParseError::new(at, sc.pos, "縦中横の中身が空"));
            }
            b.push_inline(InlineKind::TateChuYoko(parts), span(at, sc.pos), text.chars().next(), text.chars().last());
            Ok(())
        }
        "kern" => {
            let arg = read_arg(sc, false)?;
            let amount = parse_length(&arg.pieces.concat()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            b.push_inline(InlineKind::Kern(amount), span(at, sc.pos), None, None);
            Ok(())
        }
        "kenten" => {
            let mark = read_option(sc)?;
            let arg = read_arg(sc, false)?;
            let text = arg.pieces.concat();
            let mark = match mark.as_deref().map(|m| (m.chars().next(), m.chars().count())) {
                None => None,
                Some((Some(c), 1)) => Some(c),
                Some(_) => return Err(ParseError::new(at, sc.pos, "圏点の記号は一字")),
            };
            if text.is_empty() {
                return Err(ParseError::new(at, sc.pos, "圏点を付ける文字列が空"));
            }
            let (first, last) = (text.chars().next(), text.chars().last());
            b.push_inline(InlineKind::Emphasis { text, mark }, span(at, sc.pos), first, last);
            Ok(())
        }
        "jidori" => {
            let width = read_arg(sc, false);
            let text = read_arg(sc, false);
            let (width, text) = (width?, text?);
            let width = parse_length(&width.pieces.concat()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let text = text.pieces.concat();
            if text.is_empty() {
                return Err(ParseError::new(at, sc.pos, "字取りの文字列が空"));
            }
            let (first, last) = (text.chars().next(), text.chars().last());
            b.push_inline(InlineKind::Jidori { text, width }, span(at, sc.pos), first, last);
            Ok(())
        }
        "para" => {
            let arg = read_arg(sc, false)?.pieces.concat();
            let style = paragraph_style(&arg, ParagraphStyle::default()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.noindent && style.first_indent.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\noindent` のある段落に `\\para{first=…}` は書けない"));
            }
            if b.style.replace((style, arg)).is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\para` が一つの段落に二度ある"));
            }
            Ok(())
        }
        "begin" | "end" => {
            let env = read_arg(sc, false)?.pieces.concat();
            if env != "quote" {
                return Err(ParseError::new(at, sc.pos, format!("知らない環境：`{env}`（`quote` だけ）")));
            }
            if name == "end" {
                if b.quote.is_none() {
                    return Err(ParseError::new(at, sc.pos, "`\\end{quote}` に対応する `\\begin{quote}` がない"));
                }
                b.end_quote();
                return Ok(());
            }
            let opts = read_option(sc)?.unwrap_or_default();
            let quote = quote_options(&opts).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.quote.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用の中に引用は書けない"));
            }
            b.end_paragraph();
            b.quote = Some((quote, at, sc.pos));
            Ok(())
        }
        "heading" => {
            if b.quote.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用の中に見出しは書けない"));
            }
            let arg = read_arg(sc, false)?.pieces.concat();
            let h = heading_options(&arg).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.heading.replace(h).is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\heading` が一つの段落に二度ある"));
            }
            Ok(())
        }
        "sup" | "sub" | "subsup" => {
            let base = read_arg(sc, false);
            let first = read_arg(sc, false);
            let second = (name == "subsup").then(|| read_arg(sc, false));
            let base = base?.pieces.concat();
            let first = first?.pieces.concat();
            let second = second.transpose()?.map(|a| a.pieces.concat());
            let (sub, sup) = match name {
                "sup" => (None, Some(first)),
                "sub" => (Some(first), None),
                _ => (Some(first), second),
            };
            if sub.iter().chain(&sup).any(String::is_empty) {
                return Err(ParseError::new(at, sc.pos, "添え字が空"));
            }
            let chars: Vec<char> =
                [Some(&base), sub.as_ref(), sup.as_ref()].into_iter().flatten().flat_map(|s| s.chars()).collect();
            let (first, last) = (chars.first().copied(), chars.last().copied());
            // `\subsup` は下付き・上付きの順に横に並べる。
            let after = sub.into_iter().map(ScriptColumn::sub).chain(sup.map(ScriptColumn::sup)).collect();
            b.push_inline(
                InlineKind::Scripted(Scripts { base, before: Vec::new(), after }),
                span(at, sc.pos),
                first,
                last,
            );
            Ok(())
        }
        "par" => {
            // 段落のないところの `\par`（`\par\par` の二つ目など）は空き行。
            if b.paragraph_is_empty() {
                if b.quote.is_some() {
                    return Err(ParseError::new(at, sc.pos, "引用の中に空き行は書けない"));
                }
                b.blank_lines(1);
            } else {
                b.end_paragraph();
            }
            Ok(())
        }
        "newpage" => {
            let opt_at = sc.pos;
            let kind = match read_option(sc)?.as_deref().map(str::trim) {
                None => PageBreak::Page,
                Some("recto") => PageBreak::Recto,
                Some("verso") => PageBreak::Verso,
                Some("column") => PageBreak::Column,
                Some(v) => {
                    return Err(ParseError::new(
                        opt_at,
                        sc.pos,
                        format!("改ページの指定は `recto`・`verso`・`column` のどれか：`{v}`"),
                    ));
                }
            };
            if b.quote.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用の中で改ページはできない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::PageBreak(kind));
            Ok(())
        }
        "blankline" => {
            let opt_at = sc.pos;
            let n = match read_option(sc)?.as_deref() {
                None => 1,
                Some(v) => match v.trim().parse::<u32>() {
                    Ok(n) if n >= 1 => n,
                    _ => {
                        return Err(ParseError::new(opt_at, sc.pos, format!("空き行の数は 1 以上の整数：`{v}`")));
                    }
                },
            };
            if b.quote.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用の中に空き行は書けない"));
            }
            b.blank_lines(n);
            Ok(())
        }
        "newline" => {
            b.push_inline(InlineKind::LineBreak, span(at, sc.pos), None, None);
            Ok(())
        }
        "noindent" => {
            if b.style.as_ref().is_some_and(|s| s.0.first_indent.is_some()) {
                return Err(ParseError::new(at, sc.pos, "`\\para{first=…}` のある段落に `\\noindent` は書けない"));
            }
            b.noindent = true;
            Ok(())
        }
        "footnote" | "endnote" | "sidenote" | "headnote" => {
            let kind = match name {
                "footnote" => NoteKind::Footnote,
                "endnote" => NoteKind::Endnote,
                "headnote" => NoteKind::Headnote,
                _ => NoteKind::Sidenote,
            };
            let (from, to) = balanced_arg(sc)?;
            if b.in_note {
                return Err(ParseError::new(at, sc.pos, "注の中に注は書けない"));
            }
            // 引数の中は本文と同じに読む（命令を書ける。空行で段落を分ける）。
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            let mut nb = Builder { direction: b.direction, in_note: true, ..Builder::default() };
            run(&mut inner, &mut nb, errors);
            nb.end_paragraph();
            let mut body = Vec::new();
            for block in nb.blocks {
                match block {
                    Block::Paragraph(p) => body.push(p),
                    _ => return Err(ParseError::new(at, sc.pos, "注の中には段落だけを書ける")),
                }
            }
            if body.is_empty() {
                return Err(ParseError::new(at, sc.pos, "注の中身が空"));
            }
            b.push_inline(InlineKind::Note(Note { kind, body }), span(at, sc.pos), None, None);
            Ok(())
        }
        "endnotes" => {
            if b.quote.is_some() || b.in_note {
                return Err(ParseError::new(at, sc.pos, "後注は引用・注の中に置けない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::Endnotes);
            Ok(())
        }
        "textstyle" | "textbf" | "textmd" | "textit" | "textsl" | "textup" | "textrm" | "textsf" | "texttt"
        | "textmc" | "textgt" | "raise" => {
            let mut style = b.inline_style.clone();
            if name == "textstyle" || name == "raise" {
                let arg = read_arg(sc, false)?.pieces.concat();
                let arg = if name == "raise" { format!("raise={arg}") } else { arg };
                inline_style(&arg, &mut style).map_err(|m| ParseError::new(at, sc.pos, m))?;
            } else {
                match name {
                    "textbf" => style.weight = FontWeight::BOLD,
                    "textmd" => style.weight = FontWeight::REGULAR,
                    "textit" => style.shape = FontShape::Italic,
                    "textsl" => style.shape = FontShape::Oblique,
                    "textup" => style.shape = FontShape::Upright,
                    "textrm" | "textmc" => style.family.clear(),
                    "textgt" => style.family = "gothic".into(),
                    "textsf" => style.family = "sans".into(),
                    _ => style.family = "mono".into(),
                }
            }
            let (from, to) = balanced_arg(sc)?;
            // 中身は本文と同じに読み、書体だけを替える。
            b.flush_text();
            let outer = std::mem::replace(&mut b.inline_style, style);
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            run(&mut inner, b, errors);
            b.flush_text();
            b.inline_style = outer;
            Ok(())
        }
        "warichu" => {
            let arg = read_arg(sc, false)?;
            let text = arg.pieces.concat();
            if text.is_empty() {
                return Err(ParseError::new(at, sc.pos, "割注の中身が空"));
            }
            b.push_inline(
                InlineKind::Warichu(text.clone()),
                span(at, sc.pos),
                text.chars().next(),
                text.chars().last(),
            );
            Ok(())
        }
        _ => {
            while sc.peek() == Some('{') {
                let _ = read_arg(sc, false);
            }
            Err(ParseError::new(at, sc.pos, format!("知らない命令：`\\{name}`")))
        }
    }
}

/// `sc` の位置の `{…}` の後ろに後ろの添え字（`^`・`_`。`^^`・`__` ではない）が続けば、その中身。
fn group_base(sc: &Scanner<'_>) -> Option<String> {
    let mut probe = Scanner { src: sc.src, pos: sc.pos };
    let arg = read_arg(&mut probe, false).ok()?.pieces.concat();
    (!arg.is_empty() && single_mark(&sc.src[probe.pos..]).is_some()).then_some(arg)
}

/// `rest` が一つだけの `^`・`_` で始まれば、上付きか。
fn single_mark(rest: &str) -> Option<bool> {
    let mut cs = rest.chars();
    let c = cs.next()?;
    (matches!(c, '^' | '_') && cs.next() != Some(c)).then_some(c == '^')
}

/// `rest` が `^^`・`__` で始まれば、上付きか。
fn double_mark(rest: &str) -> Option<bool> {
    if rest.starts_with("^^") {
        Some(true)
    } else if rest.starts_with("__") {
        Some(false)
    } else {
        None
    }
}

/// 添え字（JLReq §3.7.1）。`sc` は `^`・`_`（直前の字が親文字）、`^^`・`__`（前に付く添え字。後ろの字が親文字）、
/// または後ろに添え字の続く `{…}`（中身が親文字）の位置にある。
///
/// - `a^1_2`・`a_2^1`：上下に重ねる。`a^1{}_2`：空の `{}` で区切り、書いた順に横に並べる。
/// - `^^1__2x`：x の前に重ねる。`^^1{}__2x`：前の列を外側から書く（`2` が x に近い）。
/// - 添え字・前の添え字の親文字は一字か `{…}`。
fn scripts(sc: &mut Scanner<'_>, b: &mut Builder) -> Result<(), ParseError> {
    let at = sc.pos;
    let err = |sc: &Scanner<'_>, m: &str| ParseError::new(at, sc.pos.max(at + 1), m);
    let (base, start, before) = if double_mark(&sc.src[sc.pos..]).is_some() {
        let mut before = script_columns(sc, true)?;
        before.reverse();
        let base = script_arg(sc).map_err(|m| err(sc, &format!("前に付く添え字の親文字：{m}")))?;
        (base, at, before)
    } else if sc.peek() == Some('{') {
        let base = read_arg(sc, false)?.pieces.concat();
        (base, at, Vec::new())
    } else {
        let (c, start) = b.pop_char().ok_or_else(|| err(sc, "添え字の親文字がない（直前に字がない）"))?;
        (c.to_string(), start, Vec::new())
    };
    let after = if single_mark(&sc.src[sc.pos..]).is_some() { script_columns(sc, false)? } else { Vec::new() };
    let chars = |c: &ScriptColumn| c.sup.clone().into_iter().chain(c.sub.clone()).collect::<String>();
    let first = before.last().map(chars).unwrap_or_else(|| base.clone()).chars().next();
    let last = after.last().map(chars).unwrap_or_else(|| base.clone()).chars().last();
    let scripts = Scripts { base, before, after };
    // 親文字は書きかけの文字列から取り出したので、空白の扱いはそのまま続ける。
    b.push_inline(InlineKind::Scripted(scripts), span(start, sc.pos), first, last);
    Ok(())
}

/// 添え字の列を、書いた順に読む（`double` なら `^^`・`__`）。空の `{}` で次の列に移る。後ろの添え字の後ろの
/// 空の `{}`（区切りでないもの）は、添え字の終わりとして読み捨てる。
fn script_columns(sc: &mut Scanner<'_>, double: bool) -> Result<Vec<ScriptColumn>, ParseError> {
    let mark = |rest: &str| if double { double_mark(rest) } else { single_mark(rest) };
    let n = if double { 2 } else { 1 };
    let mut cols = vec![ScriptColumn::default()];
    loop {
        let at = sc.pos;
        let rest = &sc.src[sc.pos..];
        if let Some(sup) = mark(rest) {
            sc.pos += n;
            let t = script_arg(sc).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let col = cols.last_mut().expect("空でない");
            let slot = if sup { &mut col.sup } else { &mut col.sub };
            if slot.replace(t).is_some() {
                let what = if sup { "上付き" } else { "下付き" };
                return Err(ParseError::new(at, sc.pos, format!("一つの列に{what}が二つある（`{{}}` で区切る）")));
            }
        } else if let Some(after) = rest.strip_prefix("{}") {
            sc.pos += 2;
            if mark(after).is_some() {
                cols.push(ScriptColumn::default());
            } else if double {
                return Err(ParseError::new(at, sc.pos, "前に付く添え字の後ろの `{}` の後ろに親文字がない"));
            } else {
                break;
            }
        } else {
            break;
        }
    }
    Ok(cols)
}

/// 添え字・前の添え字の親文字一つ：一字（エスケープも可）か `{…}`（中は文字列だけ）。
fn script_arg(sc: &mut Scanner<'_>) -> Result<String, String> {
    match sc.peek() {
        Some('{') => {
            let t = read_arg(sc, false).map_err(|e| e.message)?.pieces.concat();
            if t.is_empty() { Err("中身が空".into()) } else { Ok(t) }
        }
        Some('\\') => {
            sc.bump();
            match sc.bump() {
                Some(c) if is_escapable(c) => Ok(c.to_string()),
                _ => Err("命令は書けない（`{…}` に文字列を書く）".into()),
            }
        }
        Some(c) if !c.is_whitespace() && !matches!(c, '}' | '^' | '_') => {
            sc.bump();
            Ok(c.to_string())
        }
        _ => Err("字がない".into()),
    }
}

/// 入れ子の `{}` を許す引数を読み、中身の範囲（`{` の後ろから `}` の前まで）を返す。エスケープ（`\{` など）は
/// 括弧として数えない。
fn balanced_arg(sc: &mut Scanner<'_>) -> Result<(usize, usize), ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('{') {
        return Err(ParseError::new(at, at, "命令の後ろに `{` がない"));
    }
    sc.bump();
    let from = sc.pos;
    let mut depth = 0usize;
    loop {
        let here = sc.pos;
        match sc.bump() {
            None => return Err(ParseError::new(at, sc.pos, "引数の終わりの `}` がない")),
            Some('\\') => {
                sc.bump();
            }
            Some('{') => depth += 1,
            Some('}') if depth == 0 => return Ok((from, here)),
            Some('}') => depth -= 1,
            Some(_) => {}
        }
    }
}

/// `\ruby` の引数（位置の指定 `[kata]`・`[naka]` と、二つの `{}`）を読む。戻り値は（ルビ、親文字の文字列）。
/// `at` は命令の始まり。
fn ruby_args(sc: &mut Scanner<'_>, at: usize) -> Result<(Ruby, String), ParseError> {
    let position = ruby_option(sc);
    let base = read_arg(sc, false);
    let ruby = read_arg(sc, true);
    let (position, base, ruby) = (position?, base?, ruby?);
    let base_text = base.pieces.concat();
    let kind = make_ruby(base_text.clone(), ruby).map_err(|m| ParseError::new(at, sc.pos, m))?;
    if position.is_some() && matches!(&kind, RubyKind::Group { base, .. } if base.graphemes(true).count() > 1) {
        return Err(ParseError::new(at, sc.pos, "グループルビには位置（中付き・肩付き）を指定できない"));
    }
    Ok((Ruby { kind, position }, base_text))
}

/// 命令の後ろの `[…]`。なければ `None`。
fn read_option(sc: &mut Scanner<'_>) -> Result<Option<String>, ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('[') {
        return Ok(None);
    }
    sc.bump();
    while sc.peek().is_some_and(|c| c != ']' && c != '\n' && c != '{') {
        sc.bump();
    }
    let value = sc.src[at + 1..sc.pos].to_owned();
    if sc.peek() != Some(']') {
        return Err(ParseError::new(at, sc.pos, "`[` に対応する `]` がない"));
    }
    sc.bump();
    Ok(Some(value))
}

/// `\ruby` の後ろの `[kata]`・`[naka]`。なければ `None`。
fn ruby_option(sc: &mut Scanner<'_>) -> Result<Option<RubyPosition>, ParseError> {
    let at = sc.pos;
    match read_option(sc)?.as_deref() {
        None => Ok(None),
        Some("kata") => Ok(Some(RubyPosition::Kata)),
        Some("naka") => Ok(Some(RubyPosition::Naka)),
        Some(value) => Err(ParseError::new(at, sc.pos, format!("ルビの位置は `kata` か `naka`：`{value}`"))),
    }
}

/// `\textstyle` の引数：`キー=値` をコンマで区切った列。`family`（ファミリーの名前。`rm` は主のファミリー）、
/// `weight`（`100`〜`900`、`regular`、`bold`）、`width`（`50`〜`200`。100 が普通の幅）、`shape`
/// （`upright`・`italic`・`oblique`）、`size`（今の大きさに掛ける倍率）、`raise`（行と直角の方向に動かす量。
/// 横組では上、縦組では右が正。今の量に足す）。
fn inline_style(arg: &str, style: &mut InlineStyle) -> Result<(), String> {
    for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        let number = |lo: u16, hi: u16| {
            value
                .parse::<u16>()
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or_else(|| format!("`{key}` の値：`{value}`"))
        };
        match key {
            "family" => style.family = if value == "rm" { String::new() } else { value.to_owned() },
            "weight" => {
                style.weight = match value {
                    "regular" => FontWeight::REGULAR,
                    "bold" => FontWeight::BOLD,
                    _ => FontWeight(number(100, 900)?),
                }
            }
            "width" => style.width = FontWidth(number(50, 200)?),
            "shape" => {
                style.shape = match value {
                    "upright" => FontShape::Upright,
                    "italic" => FontShape::Italic,
                    "oblique" => FontShape::Oblique,
                    _ => return Err(format!("`shape` は `upright`・`italic`・`oblique`：`{value}`")),
                }
            }
            "size" => {
                let k = parse_scaled(value)?;
                style.size = Scaled(((i64::from(style.size.0) * i64::from(k.0)) >> 16) as i32);
            }
            "raise" => {
                let r = parse_length(value)?;
                style.raise = match (style.raise, r) {
                    (Length::Abs(a), Length::Abs(b)) => Length::Abs(a + b),
                    (Length::Abs(a), _) if a == Sp::ZERO => r,
                    _ => return Err("`raise` を単位の違う量に重ねられない".into()),
                };
            }
            _ => return Err(format!("知らないキー：`{key}`")),
        }
    }
    Ok(())
}

/// `\para` の引数：`キー=値` をコンマで区切った列。キーは `align`（`justify`・`start`・`center`・`end`・
/// `distribute`）、`start`（字下げ）、`end`（字上げ）、`first`（先頭行の字下げ。字下げからの量）。
/// `\para` の引数を読み、`base` に重ねる。
fn paragraph_style(arg: &str, base: ParagraphStyle) -> Result<ParagraphStyle, String> {
    let mut style = base;
    let mut seen = Vec::new();
    for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "align" => {
                style.align = match value {
                    "justify" => Align::Justify,
                    "start" => Align::Start,
                    "center" => Align::Center,
                    "end" => Align::End,
                    "distribute" => Align::Distribute,
                    _ => {
                        return Err(format!(
                            "`align` は `justify`・`start`・`center`・`end`・`distribute` のどれか：`{value}`"
                        ));
                    }
                }
            }
            "start" => style.start_indent = parse_length(value)?,
            "end" => style.end_indent = parse_length(value)?,
            "first" => style.first_indent = Some(parse_length(value)?),
            _ => return Err(format!("`\\para` の知らないキー：`{key}`")),
        }
    }
    Ok(style)
}

/// `\tatechuyoko` の引数を読む。中に書けるのは文字列（エスケープを含む）と `\ruby` だけ。
fn tcy_arg(sc: &mut Scanner<'_>) -> Result<Vec<TcyPart>, ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('{') {
        return Err(ParseError::new(at, at, "命令の後ろに `{` がない"));
    }
    sc.bump();
    let mut parts = Vec::new();
    let mut text = String::new();
    loop {
        let here = sc.pos;
        let Some(c) = sc.bump() else {
            return Err(ParseError::new(at, sc.pos, "引数の終わりの `}` がない"));
        };
        match c {
            '}' => break,
            '{' => {
                skip_to_close(sc, 1);
                return Err(ParseError::new(here, here + 1, "縦中横の中に `{` は書けない（入れ子は禁止）"));
            }
            '\n' | '\r' => {
                skip_to_close(sc, 0);
                return Err(ParseError::new(here, here + 1, "引数の中で改行できない"));
            }
            '\\' => match sc.peek() {
                Some(e) if is_escapable(e) => {
                    sc.bump();
                    text.push(e);
                }
                Some(e) if e.is_ascii_alphabetic() => {
                    while sc.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        sc.bump();
                    }
                    if &sc.src[here + 1..sc.pos] != "ruby" {
                        skip_to_close(sc, 0);
                        return Err(ParseError::new(here, sc.pos, "縦中横の中に書ける命令は `\\ruby` だけ"));
                    }
                    if !text.is_empty() {
                        parts.push(TcyPart::Text(std::mem::take(&mut text)));
                    }
                    let (ruby, _) = ruby_args(sc, here)?;
                    parts.push(TcyPart::Ruby(ruby));
                }
                _ => {
                    skip_to_close(sc, 0);
                    return Err(ParseError::new(here, sc.pos, "知らないエスケープ"));
                }
            },
            c => text.push(c),
        }
    }
    if !text.is_empty() {
        parts.push(TcyPart::Text(text));
    }
    Ok(parts)
}

/// 引数の終わりの `}` まで読み飛ばす（誤りの後で解析を続けるため）。`depth` は、読み飛ばしの前に
/// 開いている入れ子の `{` の数。
fn skip_to_close(sc: &mut Scanner<'_>, mut depth: usize) {
    while let Some(c) = sc.bump() {
        match c {
            '\\' => {
                sc.bump();
            }
            '{' => depth += 1,
            '}' if depth == 0 => return,
            '}' => depth -= 1,
            _ => {}
        }
    }
}

fn is_escapable(c: char) -> bool {
    matches!(c, '{' | '}' | '|' | '/' | '\\' | '^' | '_')
}

/// 命令の引数（`{…}`）の中身。
struct Arg {
    /// 区切りで分けた部分。区切りを読まないときは一つ。
    pieces: Vec<String>,
    /// 現れた区切り。
    separators: Separators,
}

#[derive(PartialEq, Eq)]
enum Separators {
    None,
    Mono,
    Jukugo,
    Mixed,
}

/// 引数を一つ読む。`split` なら `|` と `/` を区切りとして読む。
///
/// 誤りがあっても対応する `}` まで読み進める（その後ろから解析を続けられるように）。入れ子の `{…}` は
/// 誤りだが、深さを数えて外側の `}` まで読む。
fn read_arg(sc: &mut Scanner<'_>, split: bool) -> Result<Arg, ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('{') {
        return Err(ParseError::new(at, at, "命令の後ろに `{` がない"));
    }
    sc.bump();
    let mut arg = Arg { pieces: vec![String::new()], separators: Separators::None };
    let mut error = None;
    // 誤りのある引数の中の `{` の深さ。対応する `}` まで読み飛ばすのに使う。
    let mut depth = 0usize;
    loop {
        let here = sc.pos;
        let Some(c) = sc.bump() else {
            return Err(ParseError::new(at, sc.pos, "引数の終わりの `}` がない"));
        };
        let fail = |msg: &str| Some(ParseError::new(here, here + c.len_utf8(), msg));
        match c {
            '}' if depth == 0 => break,
            '}' => depth -= 1,
            '{' => {
                depth += 1;
                error = error.or_else(|| fail("引数の中に `{` は書けない（入れ子は禁止）"));
            }
            '\n' | '\r' => error = error.or_else(|| fail("引数の中で改行できない")),
            '\\' => match sc.peek() {
                Some(e) if is_escapable(e) => {
                    sc.bump();
                    arg.pieces.last_mut().expect("空でない").push(e);
                }
                _ => {
                    error = error.or_else(|| fail("引数の中に命令は書けない（入れ子は禁止）"));
                    // 命令の名前を読み飛ばす。後ろの引数の `{` は深さで数える。
                    while sc.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        sc.bump();
                    }
                }
            },
            '|' | '/' if split => {
                let kind = if c == '|' { Separators::Mono } else { Separators::Jukugo };
                arg.separators = match arg.separators {
                    Separators::None => kind,
                    s if s == kind => kind,
                    _ => Separators::Mixed,
                };
                arg.pieces.push(String::new());
            }
            _ => arg.pieces.last_mut().expect("空でない").push(c),
        }
    }
    match error {
        Some(e) => Err(e),
        None => Ok(arg),
    }
}

/// ルビの引数からルビを作る。
fn make_ruby(base: String, ruby: Arg) -> Result<RubyKind, String> {
    if base.is_empty() {
        return Err("ルビの親文字が空".into());
    }
    if ruby.pieces.iter().any(String::is_empty) {
        return Err("ルビの文字が空（区切りの前後を含む）".into());
    }
    let pairs = |pieces: Vec<String>| -> Result<Vec<RubyPair>, String> {
        let graphemes: Vec<&str> = base.graphemes(true).collect();
        if graphemes.len() != pieces.len() {
            return Err(format!(
                "ルビの区切りの数が親文字の字数と合わない（親文字 {} 字、ルビ {} 個）",
                graphemes.len(),
                pieces.len()
            ));
        }
        Ok(graphemes.into_iter().zip(pieces).map(|(b, r)| RubyPair { base: b.to_owned(), ruby: r }).collect())
    };
    match ruby.separators {
        Separators::None => Ok(RubyKind::Group { ruby: ruby.pieces.concat(), base }),
        Separators::Mono => Ok(RubyKind::Mono(pairs(ruby.pieces)?)),
        Separators::Jukugo => Ok(RubyKind::Jukugo(pairs(ruby.pieces)?)),
        Separators::Mixed => Err("ルビの区切りに `|` と `/` が両方ある".into()),
    }
}

/// 段落とインライン要素を組み立てる。
#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    inlines: Vec<Inline>,
    /// 書きかけの文字列とその範囲。
    text: String,
    text_span: SourceSpan,
    /// 段落の中で最後に置いた字（空白の扱いを決めるため）。明示的な空き・強制空白の後は `None`。
    last_char: Option<char>,
    /// まだ扱いの決まっていない空白の範囲。
    pending_ws: Option<SourceSpan>,
    /// 段落の整形（`\para`）と、その引数（見出しの既定に重ね直すため）。
    style: Option<(ParagraphStyle, String)>,
    /// 見出しの指定（`\heading`）。
    heading: Option<HeadingOptions>,
    /// 書字方向（見出しの既定のため。`None` は縦組）。
    direction: Option<Direction>,
    /// `\noindent`（先頭行の字下げを 0 にする）。
    noindent: bool,
    /// 書きかけの引用（`\begin{quote}`）と、`\begin{quote}` の範囲。段落はここに足す。
    quote: Option<(Quote, usize, usize)>,
    /// 注の中身を読んでいる（入れ子の注と、段落でないブロックを禁じる）。
    in_note: bool,
    /// 今の書体（`\textstyle` などの中）。
    inline_style: InlineStyle,
    /// 書きかけの文字列の最後の字の、原稿での始まり（添え字の親文字として取り出すため）。
    last_start: usize,
}

impl Builder {
    fn whitespace(&mut self, start: usize, end: usize) {
        let s = span(start, end);
        self.pending_ws = Some(match self.pending_ws {
            Some(p) => SourceSpan { start: p.start, end: s.end },
            None => s,
        });
    }

    /// 保留中の空白を、次の字 `next` に応じて空白にするか捨てる。
    fn resolve_ws(&mut self, next: Option<char>) {
        if let Some(ws) = self.pending_ws.take()
            && self.last_char.is_some_and(is_latin)
            && next.is_some_and(is_latin)
        {
            self.append_text(' ', ws);
        }
    }

    fn push_char(&mut self, c: char, start: usize, end: usize) {
        self.last_start = start;
        self.resolve_ws(Some(c));
        self.append_text(c, span(start, end));
        self.last_char = Some(c);
    }

    /// 書きかけの文字列の最後の字を、添え字の親文字として取り出す（字と、その原稿での始まり）。直前が字でなければ
    /// （空白・命令の後ろ）`None`。
    fn pop_char(&mut self) -> Option<(char, usize)> {
        if self.pending_ws.is_some() || self.last_char.is_none() {
            return None;
        }
        let c = self.text.pop()?;
        self.text_span.end = self.last_start as u32;
        self.last_char = self.text.chars().last();
        Some((c, self.last_start))
    }

    fn append_text(&mut self, c: char, s: SourceSpan) {
        if self.text.is_empty() {
            self.text_span = s;
        } else {
            self.text_span.end = s.end;
        }
        self.text.push(c);
    }

    /// 文字列以外のインライン要素を置く。`first`・`last` はその要素の最初・最後の字（なければ `None`）。
    fn push_inline(&mut self, kind: InlineKind, source: SourceSpan, first: Option<char>, last: Option<char>) {
        self.resolve_ws(first);
        self.flush_text();
        self.inlines.push(Inline { kind, source, style: self.inline_style.clone() });
        self.last_char = last;
    }

    fn flush_text(&mut self) {
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.inlines.push(Inline {
                kind: InlineKind::Text(text),
                source: self.text_span,
                style: self.inline_style.clone(),
            });
        }
    }

    /// 今の段落に、まだ何もないか。
    fn paragraph_is_empty(&mut self) -> bool {
        self.flush_text();
        self.inlines.is_empty()
    }

    /// 今の段落を終え、空き行を `n` 行足す（前も空き行なら、それに足す）。
    fn blank_lines(&mut self, n: u32) {
        self.end_paragraph();
        if let Some(Block::BlankLines(k)) = self.blocks.last_mut() {
            *k += n;
        } else {
            self.blocks.push(Block::BlankLines(n));
        }
    }

    fn end_paragraph(&mut self) {
        self.flush_text();
        self.pending_ws = None;
        self.last_char = None;
        let heading =
            self.heading.take().map(|h| (h, heading_defaults(h.level, self.direction.unwrap_or(Direction::Tate))));
        let base = heading.map_or_else(ParagraphStyle::default, |(_, (style, ..))| style);
        // `\para` の引数は読んだときに確かめてある。
        let mut style = match self.style.take() {
            Some((_, arg)) => paragraph_style(&arg, base).unwrap_or(base),
            None => base,
        };
        if std::mem::take(&mut self.noindent) {
            style.first_indent = Some(Length::default());
        }
        if !self.inlines.is_empty() {
            let inlines = std::mem::take(&mut self.inlines);
            let paragraph = Paragraph { inlines, style };
            if let Some((q, ..)) = &mut self.quote {
                q.paragraphs.push(paragraph);
                return;
            }
            self.blocks.push(match heading {
                None => Block::Paragraph(paragraph),
                Some((h, (_, size, lines))) => Block::Heading(Heading {
                    paragraph,
                    level: h.level,
                    size: h.size.unwrap_or(size),
                    lines: h.lines.unwrap_or(lines),
                    span: h.span,
                }),
            });
        }
    }
}

impl Builder {
    /// 引用を終える（中に段落がなければ何も足さない）。
    fn end_quote(&mut self) {
        self.end_paragraph();
        if let Some((q, ..)) = self.quote.take()
            && !q.paragraphs.is_empty()
        {
            self.blocks.push(Block::Quote(q));
        }
    }
}

/// `\begin{quote}[…]` の指定（`size`・`leading`・`start`・`end`）を読む。既定は JLReq §4.2.4 の後注の例に
/// よる：本文 9 ポイントに対して 8 ポイント、本文の字の大きさの 2 字下げ。行間は基本版面の行間を同じ比で縮める。
fn quote_options(arg: &str) -> Result<Quote, String> {
    let mut q = Quote { size: Scaled(65536 * 8 / 9), start_indent: Length::Zw(Scaled(2 * 65536)), ..Quote::default() };
    let mut seen = Vec::new();
    for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "size" => {
                let s = parse_scaled(value)?;
                if s.0 <= 0 {
                    return Err(format!("引用の字の大きさは正の数：`{value}`"));
                }
                q.size = s;
            }
            "leading" => q.leading = Some(parse_length(value)?),
            "start" => q.start_indent = parse_length(value)?,
            "end" => q.end_indent = parse_length(value)?,
            _ => return Err(format!("`quote` の知らないキー：`{key}`")),
        }
    }
    Ok(q)
}

/// `\heading` の指定。
#[derive(Clone, Copy, Debug)]
struct HeadingOptions {
    level: u8,
    size: Option<Scaled>,
    lines: Option<u32>,
    span: HeadingSpan,
}

/// `\heading` の引数（`level`・`lines`・`size`・`span`）を読む。
fn heading_options(arg: &str) -> Result<HeadingOptions, String> {
    let mut h = HeadingOptions { level: 1, size: None, lines: None, span: HeadingSpan::Column };
    let mut seen = Vec::new();
    for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        let count = |what: &str| match value.parse::<u32>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(format!("{what}は 1 以上の整数：`{value}`")),
        };
        match key {
            "level" => h.level = count("見出しの階層")?.min(u32::from(u8::MAX)) as u8,
            "lines" => h.lines = Some(count("行取りの行数")?),
            "size" => {
                let s = parse_scaled(value)?;
                if s.0 <= 0 {
                    return Err(format!("見出しの字の大きさは正の数：`{value}`"));
                }
                h.size = Some(s);
            }
            "span" => {
                h.span = match value {
                    "all" => HeadingSpan::All,
                    "column" => HeadingSpan::Column,
                    _ => return Err(format!("`span` は `all`・`column` のどちらか：`{value}`")),
                }
            }
            _ => return Err(format!("`\\heading` の知らないキー：`{key}`")),
        }
    }
    Ok(h)
}

/// 見出しの階層ごとの既定（整形、字の大きさ、行取り）。JLReq §4.1.5 の例（本文 9 ポイントに対して大見出し 14、
/// 中見出し 12、小見出し 10 ポイント。縦組は行頭そろえで、本文の字の大きさの 4・6・8 字下げ。横組の大・中見出しは
/// 中央そろえ）による。行取りは 5・3・2 行。4 以下の階層は小見出しと同じ。
fn heading_defaults(level: u8, direction: Direction) -> (ParagraphStyle, Scaled, u32) {
    let k = usize::from(level.clamp(1, 3) - 1);
    let size = Scaled(65536 * [14, 12, 10][k] / 9);
    let lines = [5, 3, 2][k];
    let align = match direction {
        Direction::Yoko if k < 2 => Align::Center,
        _ => Align::Start,
    };
    let start_indent = match direction {
        Direction::Tate => Length::Zw(Scaled(65536 * [4, 6, 8][k])),
        _ => Length::default(),
    };
    (ParagraphStyle { align, start_indent, ..ParagraphStyle::default() }, size, lines)
}

/// 空白の扱いのための、欧文の字の判定（U+0530 より前の、空白でない字）。
///
/// 組版の側の文字クラスとは別の、この記法の規則である。
fn is_latin(c: char) -> bool {
    c < '\u{0530}' && !c.is_whitespace()
}

fn span(start: usize, end: usize) -> SourceSpan {
    SourceSpan { start: start as u32, end: end as u32 }
}
