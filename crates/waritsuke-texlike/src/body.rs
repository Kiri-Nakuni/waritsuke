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
//! - 命令：`\object[…]{パス}`・`\blockobject[…]{パス}`・`\overlay[…]{パス}`（外部オブジェクト。`[…]` は
//!   [`crate::object`]）、`\endoverlay{名前}`（後ろの全ページに描く重ねて描くものを終える）。
//! - 添え字：`a^2`・`a_i`（直前の字が親文字）、`a^1_2`（上下に重ねる）、`a^1{}_2`（空の `{}` で区切って横に
//!   並べる）、`^^1__2x`（x の前に付ける）、`{xy}^2`（`{}` でまとめた親文字）。添え字は一字か `{…}`。
//! - エスケープ：`\{`、`\}`、`\|`、`\/`、`\\`、`\^`、`\_`。
//! - 命令の引数の中に命令や `{` は書けない（入れ子は禁止）。例外は縦中横の中の `\ruby`。

use unicode_segmentation::UnicodeSegmentation;
use waritsuke_core::{
    Align, Block, DiscPart, Heading, Inline, InlineKind, InlineStyle, LabelAlign, LabelPart, Leader, Length, Note,
    NoteKind, Object, PageBreak, PageRef, Paragraph, ParagraphStyle, PlaceRef, Quote, Ruby, RubyKind, RubyPair,
    RubyPosition, Scaled, ScriptColumn, ScriptedBase, SourceSpan, Subtitle, TabAlign, TabStop, TcyPart, TextRole,
    TitleItem, TitlePage, TitlePageKind,
};

use crate::ParseError;
use crate::color::ColorTable;
use crate::dimen::{parse_length, parse_scaled};
use crate::front::{FOLIO_ORDERS, FOLIO_STYLES, choose};
use crate::heading::{HeadingLevels, HeadingSpec, level_of};
use crate::list::{ListLevel, add_lengths};
use crate::style::{StyleDelta, StyleKeys};
use waritsuke_core::{BlockSpan, CodeBlock, CodeLine, CodeStyle, Fill, InlineSpan, JaWidth, Special, SpecialRole};

mod bib;
mod table;
mod theorem;

/// 本文（`src[start..]`）を読む。誤りは `errors` に足し、誤りのあった命令は読み飛ばして続ける。
pub(crate) fn parse(src: &str, start: usize, defaults: &BodyDefaults, errors: &mut Vec<ParseError>) -> Body {
    let mut sc = Scanner { src, pos: start };
    let mut b = Builder {
        levels: defaults.headings.clone(),
        align: defaults.align,
        colors: defaults.colors.clone(),
        code_family: defaults.code_family.clone(),
        bib: std::rc::Rc::new(bib::Bib::scan(src, start)),
        ..Builder::default()
    };
    run(&mut sc, &mut b, errors);
    b.end_paragraph();
    while let Some(q) = &b.quote {
        let env = q.env.name();
        errors.push(ParseError::new(q.at, q.end, format!("`\\begin{{{env}}}` に対応する `\\end{{{env}}}` がない")));
        b.end_quote();
    }
    if let Some((at, end)) = b.keep.take() {
        errors.push(ParseError::new(at, end, "`\\begin{keep}` に対応する `\\end{keep}` がない"));
        b.blocks.push(Block::KeepEnd);
    }
    if let Some(t) = b.bibliography.take() {
        errors.push(ParseError::new(
            t.at,
            t.end,
            "`\\begin{thebibliography}` に対応する `\\end{thebibliography}` がない",
        ));
    }
    if let Some(t) = b.theorem.take() {
        let env = t.env;
        errors.push(ParseError::new(t.at, t.end, format!("`\\begin{{{env}}}` に対応する `\\end{{{env}}}` がない")));
    }
    if let Some(t) = &b.title_page {
        errors.push(ParseError::new(t.at, t.end, "`\\begin{titlepage}` に対応する `\\end{titlepage}` がない"));
        if let Err(e) = b.end_title_page() {
            errors.push(e);
        }
    }
    for (_, _, at, end) in std::mem::take(&mut b.open_specials) {
        errors.push(ParseError::new(at, end, "`\\begin{special}` に対応する `\\end{special}` がない"));
    }
    Body { blocks: b.blocks, counters: b.counters, spans: b.doc_spans }
}

/// `\\disc` の `pre`・`post` の引数：文字列と `\\object[…]{パス}` を並べたもの（空白は書けない）。
fn disc_parts(src: &str) -> Result<Vec<DiscPart>, String> {
    use crate::object::{ObjectCommand, ObjectOptions};
    let mut sc = Scanner { src, pos: 0 };
    let mut parts = Vec::new();
    let mut text = String::new();
    while let Some(c) = sc.peek() {
        if c.is_whitespace() {
            return Err("`\\disc` の文字列に空白は書けない".into());
        }
        if c != '\\' {
            sc.bump();
            text.push(c);
            continue;
        }
        if !src[sc.pos..].starts_with("\\object") {
            sc.bump();
            match sc.bump() {
                Some(e) if is_escapable(e) => {
                    text.push(e);
                    continue;
                }
                _ => return Err("`\\disc` の `pre`・`post` に書ける命令は `\\object` だけ".into()),
            }
        }
        sc.pos += "\\object".len();
        let options = read_option(&mut sc).map_err(|e| e.message)?;
        let key = read_arg(&mut sc, false).map_err(|e| e.message)?.pieces.concat();
        let o = ObjectOptions::parse(ObjectCommand::Inline, &key, options.as_deref())?;
        if !text.is_empty() {
            parts.push(DiscPart::Text(std::mem::take(&mut text)));
        }
        parts.push(DiscPart::Object(o.inline()));
    }
    if !text.is_empty() {
        parts.push(DiscPart::Text(text));
    }
    Ok(parts)
}

/// 構造の節の選択肢 `role=…`（`link`・`formula`・`mark`・`script`、ほかは使う側の名前）と `lang=…`（スクリプトの
/// 言語の名前）。
fn special_role(opts: Option<&str>) -> Result<SpecialRole, String> {
    let (mut role, mut lang) = (None, None);
    for item in opts.unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match item.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("role", v)) => role = Some(v.to_owned()),
            Some(("lang", v)) => lang = Some(v.to_owned()),
            _ => return Err(format!("構造の節の選択肢は `role=…`・`lang=…`：`{item}`")),
        }
    }
    let role = role.ok_or("構造の節に `role=…` がない")?;
    if lang.is_some() && role != "script" {
        return Err("`lang` は `role=script` のときだけ書ける".into());
    }
    Ok(match role.as_str() {
        "link" => SpecialRole::Link,
        "formula" => SpecialRole::Formula,
        "mark" => SpecialRole::Mark,
        "script" => SpecialRole::Script { lang },
        _ => SpecialRole::Custom(role),
    })
}

/// LaTeX の数式部分だけを MathML にする。未知の命令は式の中に描かず、原稿の誤りとして返す。
fn tex_mathml(raw: &str, display: bool) -> Result<String, String> {
    use pulldown_latex::{Parser, RenderConfig, Storage, config::DisplayMode, push_mathml};
    let storage = Storage::new();
    let events = Parser::new(raw, &storage)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("LaTeX の数式を読めない：{e}"))?;
    let config = RenderConfig {
        display_mode: if display { DisplayMode::Block } else { DisplayMode::Inline },
        ..Default::default()
    };
    let mut mathml = String::new();
    push_mathml(&mut mathml, events.into_iter().map(Ok::<_, std::convert::Infallible>), config)
        .map_err(|e| format!("MathML に変換できない：{e}"))?;
    // pulldown-latex 0.8 は演算子の < と記号の & をそのまま書く。否定の結合文字も残す。
    // mtext は変換済みなので、字が一つの要素だけを直す。
    for (raw, escaped) in [
        ("><</", ">&lt;</"),
        (">&</", ">&amp;</"),
        ("><\u{0338}</", ">&lt;\u{0338}</"),
        (">&\u{0338}</", ">&amp;\u{0338}</"),
    ] {
        if mathml.contains(raw) {
            mathml = mathml.replace(raw, escaped);
        }
    }
    Ok(mathml)
}

/// 色の引数：`[色空間]{値}` か `{色の式}`。
fn color_arg(sc: &mut Scanner<'_>, b: &Builder, at: usize) -> Result<waritsuke_core::Color, ParseError> {
    let model = read_option(sc)?;
    let arg = read_arg(sc, false)?.pieces.concat();
    match model {
        Some(m) => ColorTable::model(m.trim(), &arg),
        None => b.colors.parse(&arg),
    }
    .map_err(|m| ParseError::new(at, sc.pos, m))
}

/// フロントマターで決まる本文の既定。
#[derive(Clone, Debug, Default)]
pub(crate) struct BodyDefaults {
    /// 見出しの階層ごとの既定。
    pub headings: HeadingLevels,
    /// 見出しでない段落のそろえ（`\para{align=…}` で段落ごとに上書きする）。
    pub align: Align,
    /// 名前で引ける色（フロントマターの `color`）。
    pub colors: ColorTable,
    /// コード（`\code`・`\begin{code}`）のファミリー（`codefamily`。空は主のファミリー）。
    pub code_family: String,
}

/// 本文を読んだ結果。
pub(crate) struct Body {
    pub blocks: Vec<Block>,
    pub counters: Vec<waritsuke_core::CounterDef>,
    /// ブロックの並びの構造の節（`\begin{special}`）。
    pub spans: Vec<BlockSpan>,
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
    if c == '-' {
        // 任意のハイフン：欧文の語の中の、ここだけで分ける位置（U+00AD）。
        b.push_char('\u{AD}', at, sc.pos);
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
            let text: String = parts.iter().map(TcyPart::text).collect();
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
        "disc" => {
            let option = read_option(sc)?;
            let pre = balanced_arg(sc).map(|(a, b)| sc.src[a..b].to_owned());
            let post = balanced_arg(sc).map(|(a, b)| sc.src[a..b].to_owned());
            let nobreak = read_arg(sc, false);
            let (pre, post, nobreak) = (pre?, post?, nobreak?.pieces.concat());
            let pre = disc_parts(&pre).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let post = disc_parts(&post).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let penalty = match option.as_deref().map(|o| o.trim()) {
                None => None,
                Some(o) => match o.strip_prefix("penalty").map(|r| r.trim_start()).and_then(|r| r.strip_prefix('=')) {
                    Some(v) => Some(
                        v.trim()
                            .parse::<u32>()
                            .map_err(|_| ParseError::new(at, sc.pos, "`\\disc` の `penalty` は 0 以上の整数"))?,
                    ),
                    None => return Err(ParseError::new(at, sc.pos, "`\\disc` の選択肢は `penalty=…` だけ")),
                },
            };
            if nobreak.contains(char::is_whitespace) {
                return Err(ParseError::new(at, sc.pos, "`\\disc` の文字列に空白は書けない"));
            }
            let (first, last) = (nobreak.chars().next(), nobreak.chars().last());
            b.push_inline(InlineKind::Discretionary { pre, post, nobreak, penalty }, span(at, sc.pos), first, last);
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
            if env == "titlepage" {
                return title_page(sc, b, name == "end", at);
            }
            if env == "thebibliography" {
                return bib::environment(sc, b, name == "end", at);
            }
            if theorem::environment(sc, b, &env, name == "end", at)? {
                return Ok(());
            }
            if env == "itemize" || env == "enumerate" || env == "description" {
                if name == "end" {
                    if b.lists.last().is_none_or(|l| l.env != env) {
                        return Err(ParseError::new(
                            at,
                            sc.pos,
                            format!("`\\end{{{env}}}` に対応する `\\begin{{{env}}}` がない"),
                        ));
                    }
                    b.end_paragraph();
                    b.lists.pop();
                    b.pending_label = None;
                    return Ok(());
                }
                let opts = read_option(sc)?.unwrap_or_default();
                let outer = b.lists.last().map_or(Length::default(), |l| l.total);
                let level = ListLevel::parse(&env, &opts, outer, span(at, sc.pos))
                    .map_err(|m| ParseError::new(at, sc.pos, m))?;
                b.end_paragraph();
                b.lists.push(level);
                return Ok(());
            }
            if env == "special" {
                if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                    return Err(ParseError::new(at, sc.pos, "ブロックの構造の節は引用・注・扉の中に置けない"));
                }
                b.end_paragraph();
                if name == "end" {
                    let Some((start, special, ..)) = b.open_specials.pop() else {
                        return Err(ParseError::new(
                            at,
                            sc.pos,
                            "`\\end{special}` に対応する `\\begin{special}` がない",
                        ));
                    };
                    if b.blocks.len() > start {
                        b.doc_spans.push(BlockSpan { range: start..b.blocks.len(), special });
                    }
                } else {
                    let opts = read_option(sc)?;
                    let key = read_arg(sc, false)?.pieces.concat();
                    let role = special_role(opts.as_deref()).map_err(|m| ParseError::new(at, sc.pos, m))?;
                    b.open_specials.push((b.blocks.len(), Special::new(role, key), at, sc.pos));
                }
                return Ok(());
            }
            if env == "table" {
                if name == "end" {
                    return Err(ParseError::new(at, sc.pos, "`\\end{table}` に対応する `\\begin{table}` がない"));
                }
                if b.in_note || b.title_page.is_some() {
                    return Err(ParseError::new(at, sc.pos, "表は注・扉の中に置けない"));
                }
                return table::table(sc, b, at, errors);
            }
            if env == "code" {
                if name == "end" {
                    return Err(ParseError::new(at, sc.pos, "`\\end{code}` に対応する `\\begin{code}` がない"));
                }
                if b.in_note || b.title_page.is_some() {
                    return Err(ParseError::new(at, sc.pos, "コードブロックは注・扉の中に置けない"));
                }
                let opts = read_option(sc)?.unwrap_or_default();
                let (lang, style) = code_options(&opts, b).map_err(|m| ParseError::new(at, sc.pos, m))?;
                // 中身は `\end{code}` までをそのまま読む（命令を解釈しない）。最初と最後の改行は除く。
                const END: &str = "\\end{code}";
                let Some(len) = sc.src[sc.pos..].find(END) else {
                    return Err(ParseError::new(at, sc.pos, "`\\begin{code}` に対応する `\\end{code}` がない"));
                };
                let body = &sc.src[sc.pos..sc.pos + len];
                let body = body.strip_prefix('\n').unwrap_or(body);
                let body = body.strip_suffix('\n').unwrap_or(body);
                let lines = if body.is_empty() { Vec::new() } else { body.split('\n').map(CodeLine::text).collect() };
                sc.pos += len + END.len();
                b.end_paragraph();
                b.push_block(Block::Code(CodeBlock::new(lines, lang, style)));
                return Ok(());
            }
            if env == "keep" {
                if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                    return Err(ParseError::new(at, sc.pos, "分割禁止のまとまりは引用・注・扉の中に置けない"));
                }
                b.end_paragraph();
                if name == "end" {
                    if b.keep.take().is_none() {
                        return Err(ParseError::new(at, sc.pos, "`\\end{keep}` に対応する `\\begin{keep}` がない"));
                    }
                    b.blocks.push(Block::KeepEnd);
                } else {
                    if b.keep.is_some() {
                        return Err(ParseError::new(at, sc.pos, "分割禁止のまとまりの中にまとまりは書けない"));
                    }
                    b.keep = Some((at, sc.pos));
                    b.blocks.push(Block::KeepStart);
                }
                return Ok(());
            }
            let Some(kind) = QuoteEnv::of(&env) else {
                return Err(ParseError::new(
                    at,
                    sc.pos,
                    format!(
                        "知らない環境：`{env}`（`quote`・`abstract`・`titleblock`・`framed`・`titlepage`・`itemize`・`enumerate`・`keep`・`special`・`code`・`table`・`thebibliography`・`proof`・`\\newtheorem` で決めた環境）"
                    ),
                ));
            };
            if name == "end" {
                if b.quote.as_ref().is_none_or(|q| q.env != kind) {
                    return Err(ParseError::new(
                        at,
                        sc.pos,
                        format!("`\\end{{{env}}}` に対応する `\\begin{{{env}}}` がない"),
                    ));
                }
                b.end_quote();
                return Ok(());
            }
            let opts = read_option(sc)?.unwrap_or_default();
            let (mut quote, title) =
                quote_options(kind, &opts, &b.colors).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用は注・扉の中に置けない"));
            }
            b.end_paragraph();
            if let Some(title) = title.filter(|t| !t.is_empty()) {
                // 要旨の題：中央そろえの太字の一行。
                let mut inline = Inline::new(InlineKind::Text(title), span(at, sc.pos));
                inline.style = StyleDelta::shorthand("textbf").expect("太字").apply(&InlineStyle::default());
                let mut style = ParagraphStyle::default();
                (style.align, style.first_indent) = (Align::Center, Some(Length::default()));
                let p = Paragraph { inlines: vec![inline], style, tabs: Vec::new(), spans: Vec::new() };
                quote.blocks.push(Block::Paragraph(p));
            }
            // 入れ子の引用：外の引用を退け、箇条書きは引用の中では閉じたものとして扱う（引用の全体を項目の下げに置く）。
            if let Some(outer) = b.quote.take() {
                b.outer_quotes.push(outer);
            }
            let lists = std::mem::take(&mut b.lists);
            b.quote = Some(OpenQuote { quote, env: kind, at, end: sc.pos, lists });
            Ok(())
        }
        "heading" => {
            if b.quote.is_some() {
                return Err(ParseError::new(at, sc.pos, "引用の中に見出しは書けない"));
            }
            let arg = read_arg(sc, false)?.pieces.concat();
            let level = level_of(&arg).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let mut spec = b.levels.spec(level);
            spec.apply(&arg).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.heading.replace((level, spec)).is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\heading` が一つの段落に二度ある"));
            }
            Ok(())
        }
        "subtitle" => {
            let (from, to) = balanced_arg(sc)?;
            let Some((_, spec)) = &b.heading else {
                return Err(ParseError::new(at, sc.pos, "`\\subtitle` は `\\heading` の後ろに書く"));
            };
            if b.subtitle.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\subtitle` が一つの見出しに二度ある"));
            }
            if matches!(spec.form, waritsuke_core::HeadingForm::RunIn | waritsuke_core::HeadingForm::CutIn) {
                return Err(ParseError::new(at, sc.pos, "同行見出し・窓見出しに副題は付けられない"));
            }
            // 中は本文と同じに読む（段落は一つ）。書体の既定は見出しの書体に副題の書体を重ねたもの。
            let face = spec.subtitle_inline_style().map_err(|e| ParseError::new(at, sc.pos, e))?;
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            let mut nb = Builder {
                levels: b.levels.clone(),
                align: b.align,
                in_note: b.in_note,
                base_face: Some(face),
                bib: b.bib.clone(),
                ..Builder::default()
            };
            run(&mut inner, &mut nb, errors);
            nb.end_paragraph();
            b.counters.append(&mut nb.counters);
            let mut blocks = nb.blocks.into_iter();
            let (Some(Block::Paragraph(p)), None) = (blocks.next(), blocks.next()) else {
                return Err(ParseError::new(at, sc.pos, "副題は空でない段落一つ"));
            };
            b.subtitle = Some(p);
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
                InlineKind::Scripted(ScriptedBase { base, before: Vec::new(), after }),
                span(at, sc.pos),
                first,
                last,
            );
            Ok(())
        }
        "par" => {
            // 段落のないところの `\par`（`\par\par` の二つ目など）は空き行。
            if b.paragraph_is_empty() {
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
            b.blank_lines(n);
            Ok(())
        }
        "tableofcontents" | "printindex" => {
            let opts = read_option(sc)?.unwrap_or_default();
            let block = if name == "tableofcontents" {
                contents_options(&opts).map(Block::Contents)
            } else {
                index_options(&opts).map(Block::Index)
            }
            .map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.quote.is_some() || b.in_note || b.title_page.is_some() || !b.lists.is_empty() {
                return Err(ParseError::new(at, sc.pos, format!("`\\{name}` は引用・注・扉・箇条書きの中に置けない")));
            }
            b.end_paragraph();
            b.blocks.push(block);
            Ok(())
        }
        "index" => {
            let arg = read_arg(sc, false)?.pieces.concat();
            let entry = index_entry(&arg).map_err(|m| ParseError::new(at, sc.pos, m))?;
            b.push_inline(InlineKind::IndexEntry(entry), span(at, sc.pos), None, None);
            Ok(())
        }
        "separator" => {
            let opts = read_option(sc)?.unwrap_or_default();
            let sep = separator(&opts, &b.colors).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "区切りは注・扉の中に置けない"));
            }
            b.end_paragraph();
            b.push_block(Block::Separator(sep));
            Ok(())
        }
        "hfill" => {
            b.push_inline(InlineKind::Fill, span(at, sc.pos), None, None);
            Ok(())
        }
        "newtheorem" => theorem::new_theorem(sc, b, at),
        "bibitem" => bib::bibitem(sc, b, at),
        "cite" => bib::cite(sc, b, at),
        "newline" => {
            b.push_inline(InlineKind::LineBreak, span(at, sc.pos), None, None);
            Ok(())
        }
        "item" if b.lists.last().is_some_and(|l| l.is_description()) => description_item(sc, b, at, errors),
        "item" => {
            let opts = item_label(sc)?;
            let Some(level) = b.lists.last_mut() else {
                return Err(ParseError::new(
                    at,
                    sc.pos,
                    "`\\item` は `itemize`・`enumerate`・`description` の中に書く",
                ));
            };
            let label = level.label(opts, span(at, sc.pos));
            b.end_paragraph();
            b.pending_label = Some(label);
            Ok(())
        }
        "label" => {
            let name = read_arg(sc, false)?.pieces.concat();
            if name.trim().is_empty() {
                return Err(ParseError::new(at, sc.pos, "`\\label` の名前が空"));
            }
            b.push_inline(InlineKind::Anchor(name.trim().into()), span(at, sc.pos), None, None);
            Ok(())
        }
        "newcounter" => {
            let counter = counter_name(sc)?;
            let parent = read_option(sc)?.map(|s| s.trim().to_owned());
            if parent.as_deref() == Some("") {
                return Err(ParseError::new(at, sc.pos, "親の名前が空"));
            }
            b.counters.push(waritsuke_core::CounterDef::new(counter, parent));
            Ok(())
        }
        "step" | "counter" | "counterref" => {
            let opts = read_option(sc)?;
            let (mut option, mut tcy) = (None, None);
            let key = if name == "step" { "label" } else { "format" };
            for item in crate::object::split_items(opts.as_deref().unwrap_or("")) {
                let Some((k, v)) = item.split_once('=') else {
                    return Err(ParseError::new(at, sc.pos, "キー=値 の形で書く"));
                };
                let value = crate::object::unquote(v.trim());
                let bad = || ParseError::new(at, sc.pos, format!("不正な指定：`{item}`"));
                match k.trim() {
                    "tcy" if name != "step" && tcy.is_none() => {
                        tcy = Some(match value {
                            "true" => true,
                            "false" => false,
                            _ => return Err(bad()),
                        })
                    }
                    k if k == key && !value.is_empty() && option.is_none() => option = Some(value.to_owned()),
                    _ => return Err(bad()),
                }
            }
            let tcy = tcy.unwrap_or(false);
            let first = counter_name(sc)?;
            let kind = match name {
                "step" => InlineKind::Step { counter: first, label: option },
                "counter" => InlineKind::Counter(waritsuke_core::CounterText {
                    counter: first,
                    format: option.unwrap_or_else(|| "1".into()),
                    text: None,
                    tcy,
                }),
                _ => InlineKind::CounterRef(waritsuke_core::CounterRefText {
                    label: first,
                    counter: counter_name(sc)?,
                    format: option.unwrap_or_else(|| "1".into()),
                    text: None,
                    tcy,
                }),
            };
            if name == "step" {
                // 幅を持たない命令の前後でも、欧文の単語間の空白を保つ。
                b.flush_text();
                b.inlines.push(Inline::new(kind, span(at, sc.pos)));
                b.styles.push(b.inline_style.clone());
            } else {
                b.push_inline(kind, span(at, sc.pos), Some('0'), Some('0'));
            }
            Ok(())
        }
        "pageref" => {
            let opts = read_option(sc)?;
            let name = read_arg(sc, false)?.pieces.concat();
            let r = page_ref(name.trim(), opts.as_deref().unwrap_or("")).map_err(|m| ParseError::new(at, sc.pos, m))?;
            b.push_inline(InlineKind::PageRef(r), span(at, sc.pos), Some('0'), Some('0'));
            Ok(())
        }
        "placeref" => {
            let opts = read_option(sc)?;
            let target = read_arg(sc, false)?.pieces.concat();
            // 参照の位置のアンカーの名前は、原稿の中の位置から作る（一つの原稿の中で重ならない）。
            let r = place_ref(&format!("#placeref@{at}"), target.trim(), opts.as_deref().unwrap_or(""))
                .map_err(|m| ParseError::new(at, sc.pos, m))?;
            let (first, last) = (r.after.chars().next(), r.after.chars().last());
            b.push_inline(InlineKind::PlaceRef(r), span(at, sc.pos), first, last);
            Ok(())
        }
        "tab" => {
            b.push_inline(InlineKind::Tab, span(at, sc.pos), None, None);
            Ok(())
        }
        "tabstop" => {
            let arg = read_arg(sc, false)?.pieces.concat();
            let stop = tab_stop(&arg, span(at, sc.pos)).map_err(|m| ParseError::new(at, sc.pos, m))?;
            b.tabs.push(stop);
            Ok(())
        }
        "noindent" => {
            if b.style.as_ref().is_some_and(|s| s.0.first_indent.is_some()) {
                return Err(ParseError::new(at, sc.pos, "`\\para{first=…}` のある段落に `\\noindent` は書けない"));
            }
            b.noindent = true;
            Ok(())
        }
        "formula" => {
            let opts = read_option(sc)?;
            let (from, to) = balanced_arg(sc)?;
            let mut alt = None;
            let mut display = None;
            let mut lines = None;
            let mut mode = None;
            for item in crate::object::split_items(opts.as_deref().unwrap_or_default()) {
                let Some((key, value)) = item.split_once('=') else {
                    return Err(ParseError::new(at, sc.pos, format!("`キー=値` の形でない：`{item}`")));
                };
                let (key, value) = (key.trim(), crate::object::unquote(value.trim()));
                match key {
                    "alt" if alt.is_none() => alt = Some(value.to_owned()),
                    "display" if display.is_none() => {
                        display = Some(
                            value
                                .parse::<bool>()
                                .map_err(|_| ParseError::new(at, sc.pos, "`display` は `true`・`false`"))?,
                        );
                    }
                    "lines" if lines.is_none() => {
                        let Ok(n @ 1..) = value.parse::<u32>() else {
                            return Err(ParseError::new(at, sc.pos, "`lines` は 1 以上の整数"));
                        };
                        lines = Some(n);
                    }
                    "mode" if mode.is_none() => mode = Some(value),
                    "alt" | "display" | "lines" | "mode" => {
                        return Err(ParseError::new(at, sc.pos, format!("`{key}` が二度指定された")));
                    }
                    _ => return Err(ParseError::new(at, sc.pos, format!("数式の未知のキー：`{key}`"))),
                }
            }
            let display = display.unwrap_or_default();
            let raw = &sc.src[from..to];
            let source = match mode.unwrap_or("mathml") {
                "mathml" => raw.to_owned(),
                "tex" => {
                    alt.get_or_insert_with(|| raw.to_owned());
                    tex_mathml(raw, display).map_err(|m| ParseError::new(from, to, m))?
                }
                _ => return Err(ParseError::new(at, sc.pos, "数式の `mode` は `mathml`・`tex`")),
            };
            let f = waritsuke_core::Formula { source, alt: alt.unwrap_or_default(), display, lines };
            b.push_inline(InlineKind::Formula(f), span(at, sc.pos), None, None);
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
            let mut nb = Builder {
                levels: b.levels.clone(),
                align: b.align,
                in_note: true,
                bib: b.bib.clone(),
                ..Builder::default()
            };
            run(&mut inner, &mut nb, errors);
            nb.end_paragraph();
            b.counters.append(&mut nb.counters);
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
        "object" | "blockobject" | "overlay" => {
            use crate::object::{ObjectCommand, ObjectOptions};
            let command = match name {
                "object" => ObjectCommand::Inline,
                "blockobject" => ObjectCommand::Block,
                _ => ObjectCommand::Overlay,
            };
            let options_start = sc.pos + 1;
            let options = read_option(sc)?;
            let key = read_arg(sc, false)?.pieces.concat();
            let o =
                ObjectOptions::parse(command, &key, options.as_deref()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            if command == ObjectCommand::Inline {
                b.push_inline(InlineKind::Object(o.inline()), span(at, sc.pos), None, None);
                return Ok(());
            }
            if b.in_note {
                return Err(ParseError::new(at, sc.pos, format!("`\\{name}` は注の中に置けない")));
            }
            b.end_paragraph();
            let block = match command {
                ObjectCommand::Block => {
                    let caption = if let Some(range) = &o.caption_range {
                        let mut inner =
                            Scanner { src: &sc.src[..options_start + range.end], pos: options_start + range.start };
                        let mut nb = Builder {
                            align: b.align,
                            levels: b.levels.clone(),
                            bib: b.bib.clone(),
                            ..Builder::default()
                        };
                        run(&mut inner, &mut nb, errors);
                        nb.end_paragraph();
                        b.counters.append(&mut nb.counters);
                        let mut blocks = nb.blocks.into_iter();
                        let paragraph = match (blocks.next(), blocks.next()) {
                            (Some(Block::Paragraph(p)), None) => p,
                            (None, None) => Paragraph::default(),
                            _ => return Err(ParseError::new(at, sc.pos, "キャプションは段落一つ")),
                        };
                        let mut c = waritsuke_core::Caption::new(paragraph);
                        c.side = o.caption_side;
                        c.gap = o.caption_gap;
                        Some(c)
                    } else {
                        None
                    };
                    Block::Object(o.block(caption))
                }
                _ => Block::Overlay(o.overlay()),
            };
            b.push_block(block);
            Ok(())
        }
        "endoverlay" => {
            let name = read_arg(sc, false)?.pieces.concat();
            if name.trim().is_empty() {
                return Err(ParseError::new(at, sc.pos, "`\\endoverlay` の引数（名前）が空"));
            }
            if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\endoverlay` は引用・注・扉の中に置けない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::OverlayEnd(name.trim().into()));
            Ok(())
        }
        "pagecolor" | "nopagecolor" => {
            if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, format!("`\\{name}` は引用・注・扉の中に置けない")));
            }
            let color = if name == "pagecolor" { Some(color_arg(sc, b, at)?) } else { None };
            b.end_paragraph();
            b.blocks.push(Block::PageColor(color.map(waritsuke_core::Fill::new)));
            Ok(())
        }
        "special" | "href" | "mark" => {
            let special = match name {
                "special" => {
                    let opts = read_option(sc)?;
                    let key = read_arg(sc, false)?.pieces.concat();
                    let role = special_role(opts.as_deref()).map_err(|m| ParseError::new(at, sc.pos, m))?;
                    Special::new(role, key)
                }
                "href" => Special::new(SpecialRole::Link, read_arg(sc, false)?.pieces.concat()),
                _ => Special::new(SpecialRole::Mark, read_option(sc)?.unwrap_or_default()),
            };
            let (from, to) = balanced_arg(sc)?;
            b.flush_text();
            let (start, paragraphs) = (b.inlines.len(), b.paragraphs);
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            run(&mut inner, b, errors);
            b.flush_text();
            if b.paragraphs != paragraphs {
                return Err(ParseError::new(at, sc.pos, format!("`\\{name}` の中身に段落の区切りは書けない")));
            }
            if b.inlines.len() > start {
                b.spans.push(InlineSpan { range: start..b.inlines.len(), special });
            }
            Ok(())
        }
        "code" => {
            // 中身はそのまま字にする（命令を解釈しない）。
            let (from, to) = balanced_arg(sc)?;
            let text = sc.src[from..to].to_owned();
            let style =
                b.inline_style.then(&StyleDelta::code(&b.code_family)).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let outer = std::mem::replace(&mut b.inline_style, style);
            let (first, last) = (text.chars().next(), text.chars().last());
            b.push_inline(InlineKind::Text(text), span(from, to), first, last);
            b.inline_style = outer;
            Ok(())
        }
        "url" => {
            // 中身はそのまま字にし（命令を解釈しない）、URL の規則で改行する。リンクの構造の節（鍵は中身）で包む。
            let (from, to) = balanced_arg(sc)?;
            let text = sc.src[from..to].trim().to_owned();
            if text.is_empty() {
                return Err(ParseError::new(at, sc.pos, "`\\url` の中身が空"));
            }
            let style =
                b.inline_style.then(&StyleDelta::role(TextRole::Url)).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let outer = std::mem::replace(&mut b.inline_style, style);
            let (first, last) = (text.chars().next(), text.chars().last());
            let special = Special::new(SpecialRole::Link, text.clone());
            b.push_inline(InlineKind::Text(text), span(from, to), first, last);
            b.inline_style = outer;
            let k = b.inlines.len();
            b.spans.push(InlineSpan { range: k - 1..k, special });
            Ok(())
        }
        "textcolor" | "colorbox" => {
            let color = color_arg(sc, b, at)?;
            let delta = if name == "textcolor" { StyleDelta::color(color) } else { StyleDelta::background(color) };
            let style = b.inline_style.then(&delta).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let (from, to) = balanced_arg(sc)?;
            b.flush_text();
            let outer = std::mem::replace(&mut b.inline_style, style);
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            run(&mut inner, b, errors);
            b.flush_text();
            b.inline_style = outer;
            Ok(())
        }
        "folio" => {
            let opts = read_option(sc)?;
            let mut n = waritsuke_core::Numbering::default();
            for item in crate::object::split_items(opts.as_deref().unwrap_or("")) {
                let Some((k, v)) = item.split_once('=') else {
                    return Err(ParseError::new(at, sc.pos, "キー=値 の形で書く"));
                };
                let (k, v) = (k.trim(), crate::object::unquote(v.trim()));
                let bad = |m: String| ParseError::new(at, sc.pos, m);
                match k {
                    "start" => n.start = v.parse().map_err(|_| bad(format!("`start` は 0 以上の整数：`{v}`")))?,
                    "style" => n.style = choose(k, v, &FOLIO_STYLES).map_err(bad)?,
                    "order" => n.order = choose(k, v, &FOLIO_ORDERS).map_err(bad)?,
                    _ => return Err(bad(format!("`\\folio` に `{k}` はない"))),
                }
            }
            if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\folio` は引用・注・扉の中に置けない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::Folio(n));
            Ok(())
        }
        "nofolio" => {
            if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\nofolio` は引用・注・扉の中に置けない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::NoFolio);
            Ok(())
        }
        "floatbarrier" => {
            if b.quote.is_some() || b.in_note || b.title_page.is_some() {
                return Err(ParseError::new(at, sc.pos, "`\\floatbarrier` は引用・注・扉の中に置けない"));
            }
            b.end_paragraph();
            b.blocks.push(Block::FloatBarrier);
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
        | "textmc" | "textgt" | "raise" | "uline" | "uwave" | "sout" => {
            let delta = if name == "textstyle" || name == "raise" {
                let arg = read_arg(sc, false)?.pieces.concat();
                let arg = if name == "raise" { format!("raise={arg}") } else { arg };
                StyleDelta::parse(&arg, StyleKeys::All, &b.colors).map_err(|m| ParseError::new(at, sc.pos, m))?
            } else {
                StyleDelta::shorthand(name).expect("略記の命令")
            };
            let style = b.inline_style.then(&delta).map_err(|m| ParseError::new(at, sc.pos, m))?;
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
        // 物理量（JLReq 附属書 A の cl-25）：`\qty{数}{単位}`・`\unit{単位}`・`\quantity{量記号}`。
        "qty" | "unit" | "quantity" => {
            if name == "qty" {
                let (from, to) = balanced_arg(sc)?;
                b.flush_text();
                let mut inner = Scanner { src: &sc.src[..to], pos: from };
                run(&mut inner, b, errors);
                b.flush_text();
            }
            let role = if name == "quantity" { TextRole::Quantity } else { TextRole::Unit };
            let style = b.inline_style.then(&StyleDelta::role(role)).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let (from, to) = balanced_arg(sc)?;
            b.flush_text();
            let outer = std::mem::replace(&mut b.inline_style, style);
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            run(&mut inner, b, errors);
            b.flush_text();
            b.inline_style = outer;
            Ok(())
        }
        "mbox" => {
            // 中身は本文と同じに読み、中で改行しない。
            let style = b.inline_style.then(&StyleDelta::no_break()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            let (from, to) = balanced_arg(sc)?;
            b.flush_text();
            let outer = std::mem::replace(&mut b.inline_style, style);
            let mut inner = Scanner { src: &sc.src[..to], pos: from };
            run(&mut inner, b, errors);
            b.flush_text();
            b.inline_style = outer;
            Ok(())
        }
        "furiwake" => {
            let options = read_option(sc)?;
            // `|` で項目、`/` で項目の中の行を分ける。
            let mut items: Vec<Vec<Vec<TcyPart>>> = vec![Vec::new()];
            let mut slash = false;
            for (line, sep) in parts_arg(sc, "振分け", true)? {
                if line.is_empty() {
                    return Err(ParseError::new(at, sc.pos, "振分けの行が空（区切りの前後を含む）"));
                }
                if !slash && !items.last().expect("空でない").is_empty() {
                    items.push(Vec::new());
                }
                items.last_mut().expect("空でない").push(line);
                slash = sep == '/';
            }
            let mut f = crate::object::furiwake(options.as_deref()).map_err(|m| ParseError::new(at, sc.pos, m))?;
            f.items = items;
            b.push_inline(InlineKind::Furiwake(f), span(at, sc.pos), None, None);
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
    let mut start = sc.pos;
    let scripts = read_scripts(sc, || {
        b.pop_char().map(|(c, at)| {
            start = at;
            c
        })
    })?;
    let chars = |c: &ScriptColumn| c.sup.clone().into_iter().chain(c.sub.clone()).collect::<String>();
    let first = scripts.before.last().map(chars).unwrap_or_else(|| scripts.base.clone()).chars().next();
    let last = scripts.after.last().map(chars).unwrap_or_else(|| scripts.base.clone()).chars().last();
    // 親文字は書きかけの文字列から取り出したので、空白の扱いはそのまま続ける。
    b.push_inline(InlineKind::Scripted(scripts), span(start, sc.pos), first, last);
    Ok(())
}

/// 添え字を一つ読む（[`scripts`] の書き方）。`^`・`_` で始まれば、`prev` で直前の字を取り出して親文字にする。
fn read_scripts(sc: &mut Scanner<'_>, prev: impl FnOnce() -> Option<char>) -> Result<ScriptedBase, ParseError> {
    let at = sc.pos;
    let err = |sc: &Scanner<'_>, m: &str| ParseError::new(at, sc.pos.max(at + 1), m);
    let (base, before) = if double_mark(&sc.src[sc.pos..]).is_some() {
        let mut before = script_columns(sc, true)?;
        before.reverse();
        let base = script_arg(sc).map_err(|m| err(sc, &format!("前に付く添え字の親文字：{m}")))?;
        (base, before)
    } else if sc.peek() == Some('{') {
        (read_arg(sc, false)?.pieces.concat(), Vec::new())
    } else {
        let c = prev().ok_or_else(|| err(sc, "添え字の親文字がない（直前に字がない）"))?;
        (c.to_string(), Vec::new())
    };
    let after = if single_mark(&sc.src[sc.pos..]).is_some() { script_columns(sc, false)? } else { Vec::new() };
    Ok(ScriptedBase { base, before, after })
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

fn counter_name(sc: &mut Scanner<'_>) -> Result<String, ParseError> {
    let at = sc.pos;
    let arg = read_arg(sc, false)?.pieces.concat();
    let name = arg.trim();
    if name.is_empty() {
        return Err(ParseError::new(at, sc.pos, "カウンタかラベルの名前が空"));
    }
    Ok(name.into())
}

/// 命令の後ろの `[…]`。なければ `None`。
fn read_option(sc: &mut Scanner<'_>) -> Result<Option<String>, ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('[') {
        return Ok(None);
    }
    sc.bump();
    // `"…"` の中は `]`・`{` も値の字（括弧の字などを書くため）。
    let mut quoted = false;
    while let Some(c) = sc.peek().filter(|&c| c != '\n' && (quoted || (c != ']' && c != '{'))) {
        quoted ^= c == '"';
        sc.bump();
    }
    let value = sc.src[at + 1..sc.pos].to_owned();
    if sc.peek() != Some(']') {
        return Err(ParseError::new(at, sc.pos, "`[` に対応する `]` がない"));
    }
    sc.bump();
    Ok(Some(value))
}

/// 定義リストの `\item[見出し語]`：見出し語（命令を書ける）を太字で段落の先頭に置き、後ろに空きを置く。
fn description_item(
    sc: &mut Scanner<'_>,
    b: &mut Builder,
    at: usize,
    errors: &mut Vec<ParseError>,
) -> Result<(), ParseError> {
    if sc.peek() != Some('[') {
        return Err(ParseError::new(at, sc.pos, "`description` の `\\item` には見出し語 `[…]` を書く"));
    }
    sc.bump();
    // 対応する `]`（`{…}` の中の `]` は数えない）。
    let from = sc.pos;
    let mut depth = 0usize;
    let to = loop {
        match sc.bump() {
            None => return Err(ParseError::new(at, sc.pos, "`[` に対応する `]` がない")),
            Some('\\') => {
                sc.bump();
            }
            Some('{') => depth += 1,
            Some('}') => depth = depth.saturating_sub(1),
            Some(']') if depth == 0 => break sc.pos - 1,
            _ => {}
        }
    };
    b.end_paragraph();
    let gap = b.lists.last_mut().expect("定義リストの中").start_term();
    let bold = b
        .inline_style
        .then(&StyleDelta::shorthand("textbf").expect("太字"))
        .map_err(|m| ParseError::new(at, sc.pos, m))?;
    let outer = std::mem::replace(&mut b.inline_style, bold);
    let paragraphs = b.paragraphs;
    let mut inner = Scanner { src: &sc.src[..to], pos: from };
    run(&mut inner, b, errors);
    b.flush_text();
    b.inline_style = outer;
    if b.paragraphs != paragraphs {
        return Err(ParseError::new(at, sc.pos, "見出し語に段落の区切りは書けない"));
    }
    b.push_inline(InlineKind::Kern(gap), span(at, sc.pos), None, None);
    while sc.peek().is_some_and(char::is_whitespace) {
        sc.bump();
    }
    Ok(())
}

/// `\item[…]` のラベル。文字列（エスケープを含む）と `\tatechuyoko{…}`・`\ruby` を書ける。`[` がなければ `None`。
fn item_label(sc: &mut Scanner<'_>) -> Result<Option<Vec<LabelPart>>, ParseError> {
    let at = sc.pos;
    if sc.peek() != Some('[') {
        return Ok(None);
    }
    sc.bump();
    let mut parts = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, parts: &mut Vec<LabelPart>| {
        if !text.is_empty() {
            parts.push(LabelPart::Plain(TcyPart::Text(std::mem::take(text))));
        }
    };
    loop {
        let here = sc.pos;
        match sc.bump() {
            None | Some('\n' | '\r') => return Err(ParseError::new(at, sc.pos, "`[` に対応する `]` がない")),
            Some(']') => break,
            Some('{' | '}') => return Err(ParseError::new(here, sc.pos, "`\\item[…]` の中に `{`・`}` は書けない")),
            Some('\\') => match sc.peek() {
                Some(e) if is_escapable(e) => {
                    sc.bump();
                    text.push(e);
                }
                Some(e) if e.is_ascii_alphabetic() => {
                    while sc.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        sc.bump();
                    }
                    flush(&mut text, &mut parts);
                    match &sc.src[here + 1..sc.pos] {
                        "tatechuyoko" => parts.push(LabelPart::TateChuYoko(tcy_arg(sc)?)),
                        "ruby" => parts.push(LabelPart::Plain(TcyPart::Ruby(ruby_args(sc, here)?.0))),
                        _ => {
                            return Err(ParseError::new(
                                here,
                                sc.pos,
                                "`\\item[…]` の中に書ける命令は `\\tatechuyoko`・`\\ruby` だけ",
                            ));
                        }
                    }
                }
                _ => return Err(ParseError::new(here, sc.pos, "知らないエスケープ")),
            },
            Some(c) => text.push(c),
        }
    }
    flush(&mut text, &mut parts);
    if parts.is_empty() {
        return Err(ParseError::new(at, sc.pos, "`\\item[…]` のラベルが空"));
    }
    Ok(Some(parts))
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

/// `\para` の引数：`キー=値` をコンマで区切った列。キーは `align`（`justify`・`start`・`center`・`end`・
/// `distribute`）、`start`（字下げ）、`end`（字上げ）、`first`（先頭行の字下げ。字下げからの量）。
/// `\para` の引数を読み、`base` に重ねる。
pub(crate) fn paragraph_style(arg: &str, base: ParagraphStyle) -> Result<ParagraphStyle, String> {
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

/// `\pageref[width=3zw, align=center, tcy=false, format=第1頁]{名前}` を読む。
fn page_ref(name: &str, opts: &str) -> Result<PageRef, String> {
    if name.is_empty() {
        return Err("`\\pageref` の名前が空".into());
    }
    let mut r = PageRef {
        name: name.into(),
        width: Length::Zw(Scaled(3 * 65536)),
        align: LabelAlign::Center,
        tcy: false,
        format: None,
        text: None,
    };
    let mut seen = Vec::new();
    for item in opts.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "width" => r.width = parse_length(value)?,
            "align" => {
                r.align = match value {
                    "start" => LabelAlign::Start,
                    "center" => LabelAlign::Center,
                    "end" => LabelAlign::End,
                    _ => return Err(format!("`align` は `start`・`center`・`end` のどれか：`{value}`")),
                }
            }
            "tcy" => {
                r.tcy = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("`tcy` は `true`・`false` のどちらか：`{value}`")),
                }
            }
            "format" => {
                if !value.chars().any(|c| waritsuke_core::NUMBER_TOKENS.contains(&c)) {
                    return Err(format!("`format` に番号の字（`1`・`a`・`A`・`i`・`I`・`一`・`①`）がない：`{value}`"));
                }
                r.format = Some(value.into());
            }
            _ => return Err(format!("`\\pageref` の知らないキー：`{key}`")),
        }
    }
    Ok(r)
}

/// `\placeref[before=上図, after=下図, spreadbefore=…, spreadafter=…, earlier=…, later=次ページの図]{参照先}` を読む。
fn place_ref(name: &str, target: &str, opts: &str) -> Result<PlaceRef, String> {
    if target.is_empty() {
        return Err("`\\placeref` の参照先が空".into());
    }
    let mut r = PlaceRef {
        name: name.into(),
        target: target.into(),
        before: String::new(),
        after: String::new(),
        spread_before: None,
        spread_after: None,
        earlier: None,
        later: None,
        text: None,
    };
    let mut seen = Vec::new();
    for item in opts.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim().to_string());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "before" => r.before = value,
            "after" => r.after = value,
            "spreadbefore" => r.spread_before = Some(value),
            "spreadafter" => r.spread_after = Some(value),
            "earlier" => r.earlier = Some(value),
            "later" => r.later = Some(value),
            _ => return Err(format!("`\\placeref` の知らないキー：`{key}`")),
        }
    }
    if r.before.is_empty() || r.after.is_empty() {
        return Err("`\\placeref` には `before` と `after` が要る".into());
    }
    Ok(r)
}

/// `\tabstop{at=…, align=…, char=…, leader=…, leaderimage=…, leaderlength=…, leadercut=…}` の引数を読む。
fn tab_stop(arg: &str, source: SourceSpan) -> Result<TabStop, String> {
    let mut at = None;
    let mut align = TabAlign::Start;
    let (mut leader, mut image, mut length, mut cut) = (None, None, None, None);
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
        let one_char = |what: &str| {
            let mut cs = value.chars();
            match (cs.next(), cs.next()) {
                (Some(c), None) => Ok(c),
                _ => Err(format!("`{what}` は一字：`{value}`")),
            }
        };
        match key {
            "at" => at = Some(parse_length(value)?),
            "align" => {
                align = match value {
                    "start" => TabAlign::Start,
                    "end" => TabAlign::End,
                    "center" => TabAlign::Center,
                    _ => return Err(format!("`align` は `start`・`end`・`center` のどれか：`{value}`")),
                }
            }
            "char" => align = TabAlign::Char(one_char("char")?),
            "leader" => leader = Some(one_char("leader")?),
            "leaderimage" => image = Some(value.to_string()),
            "leaderlength" => length = Some(parse_length(value)?),
            "leadercut" => cut = Some(parse_length(value)?),
            _ => return Err(format!("`\\tabstop` の知らないキー：`{key}`")),
        }
    }
    if seen.contains(&"char") && seen.contains(&"align") {
        return Err("`\\tabstop` に `align` と `char` は一緒に書けない".into());
    }
    let at = at.ok_or("`\\tabstop` に `at`（タブ位置）がない")?;
    let leader = match (leader, image) {
        (Some(_), Some(_)) => return Err("`leader` と `leaderimage` は一緒に書けない".into()),
        (Some(c), None) => Some(Leader::Char(c)),
        (None, Some(key)) => Some(Leader::Image {
            object: Object { key, source, ..Object::default() },
            length: length.ok_or("`leaderimage` には `leaderlength`（一単位の長さ）が要る")?,
            cut,
        }),
        (None, None) if length.is_some() || cut.is_some() => {
            return Err("`leaderlength`・`leadercut` は `leaderimage` と一緒に書く".into());
        }
        (None, None) => None,
    };
    Ok(TabStop { position: at, align, leader })
}

/// `\tatechuyoko` の引数を読む。中に書けるのは文字列（エスケープを含む）と `\ruby` だけ。
fn tcy_arg(sc: &mut Scanner<'_>) -> Result<Vec<TcyPart>, ParseError> {
    Ok(parts_arg(sc, "縦中横", false)?.pop().map(|(p, _)| p).unwrap_or_default())
}

/// 縦中横の中身と同じ要素の引数を読む。`split` なら、エスケープしない `|`・`/` で区切り、区切りの前の要素の
/// 並びと、区切りの字（最後は `}`）の列を返す。
fn parts_arg(sc: &mut Scanner<'_>, what: &str, split: bool) -> Result<Vec<(Vec<TcyPart>, char)>, ParseError> {
    let mut out = Vec::new();
    let at = sc.pos;
    if sc.peek() != Some('{') {
        return Err(ParseError::new(at, at, "命令の後ろに `{` がない"));
    }
    sc.bump();
    let mut parts = Vec::new();
    let mut text = String::new();
    loop {
        let here = sc.pos;
        // 添え字（JLReq §3.7.1 の注）。`^`・`_` の親文字は直前の字。
        if matches!(sc.peek(), Some('^' | '_')) || (sc.peek() == Some('{') && group_base(sc).is_some()) {
            let scripts = read_scripts(sc, || text.pop()).inspect_err(|_| skip_to_close(sc, 0))?;
            if !text.is_empty() {
                parts.push(TcyPart::Text(std::mem::take(&mut text)));
            }
            parts.push(TcyPart::Scripted(scripts));
            continue;
        }
        let Some(c) = sc.bump() else {
            return Err(ParseError::new(at, sc.pos, "引数の終わりの `}` がない"));
        };
        match c {
            '}' => break,
            '|' | '/' if split => {
                if !text.is_empty() {
                    parts.push(TcyPart::Text(std::mem::take(&mut text)));
                }
                out.push((std::mem::take(&mut parts), c));
            }
            '{' => {
                skip_to_close(sc, 1);
                return Err(ParseError::new(here, here + 1, format!("{what}の中に `{{` は書けない（入れ子は禁止）")));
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
                        return Err(ParseError::new(here, sc.pos, format!("{what}の中に書ける命令は `\\ruby` だけ")));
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
    out.push((parts, '}'));
    Ok(out)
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
    counters: Vec<waritsuke_core::CounterDef>,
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
    heading: Option<(u8, HeadingSpec)>,
    /// 見出しの階層ごとの既定。
    levels: HeadingLevels,
    /// 見出しでない段落のそろえの既定。
    align: Align,
    /// 見出しの副題（`\subtitle`）。
    subtitle: Option<Paragraph>,
    /// 見出しでない段落の既定の書体（副題の中身を読むとき、見出しの書体）。`None` は主の書体。
    base_face: Option<InlineStyle>,
    /// `\noindent`（先頭行の字下げを 0 にする）。
    noindent: bool,
    /// `\tabstop` で足したタブ位置（書いた順）。
    tabs: Vec<TabStop>,
    /// 開いている箇条書き（外側から順）。
    lists: Vec<ListLevel>,
    /// `\item` のラベル。次に閉じる段落の先頭に置く。
    pending_label: Option<Inline>,
    /// 書きかけの引用（`\begin{quote}`・`abstract`・`titleblock`・`framed`）のいちばん内側。ブロックはここに足す。
    quote: Option<OpenQuote>,
    /// 書きかけの、外側の引用（外から順）。
    outer_quotes: Vec<OpenQuote>,
    /// 開いている分割禁止のまとまり（`\begin{keep}` の範囲）。
    keep: Option<(usize, usize)>,
    /// 書きかけの扉（`\begin{titlepage}`）。
    title_page: Option<OpenTitlePage>,
    /// 注の中身を読んでいる（入れ子の注と、段落でないブロックを禁じる）。
    in_note: bool,
    /// 今の書体（`\textstyle` などの中）。段落の終わりに、段落の既定の書体（見出しなら階層の書体）に重ねる。
    inline_style: StyleDelta,
    /// `inlines` の要素ごとの書体。
    styles: Vec<StyleDelta>,
    /// 書きかけの文字列の最後の字の、原稿での始まり（添え字の親文字として取り出すため）。
    last_start: usize,
    /// 名前で引ける色。
    colors: ColorTable,
    code_family: String,
    /// 今の段落の構造の節（`inlines` の番号の範囲）。
    spans: Vec<InlineSpan>,
    /// 終えた段落の数（構造の節の中身が段落をまたがないことを確かめる）。
    paragraphs: usize,
    /// 開いているブロックの構造の節：始まりのブロックの番号、節、`\begin{special}` の範囲。
    open_specials: Vec<(usize, Special, usize, usize)>,
    /// 閉じたブロックの構造の節。
    doc_spans: Vec<BlockSpan>,
    /// `\newtheorem` で決めた環境。
    theorems: Vec<theorem::TheoremDef>,
    /// 開いている定理・証明。
    theorem: Option<theorem::OpenTheorem>,
    /// 次の段落の頭に置く要素と書体（定理・証明の見出し）。
    pending_lead: Vec<(Inline, StyleDelta)>,
    /// 原稿の中の文献（入れ子の読み取りと共有する）。
    bib: std::rc::Rc<bib::Bib>,
    /// 開いている文献の一覧と、読んだ `\bibitem` の鍵。
    bibliography: Option<bib::OpenBib>,
    bib_seen: std::collections::HashSet<String>,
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
        self.inlines.push(Inline::new(kind, source));
        self.styles.push(self.inline_style.clone());
        self.last_char = last;
    }

    fn flush_text(&mut self) {
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.inlines.push(Inline::new(InlineKind::Text(text), self.text_span));
            self.styles.push(self.inline_style.clone());
        }
    }

    /// 今の段落に、まだ何もないか。
    fn paragraph_is_empty(&mut self) -> bool {
        self.flush_text();
        self.inlines.is_empty()
    }

    /// 今の段落を終え、空き行を `n` 行足す（前も空き行なら、それに足す）。引用の中なら引用に足す。
    fn blank_lines(&mut self, n: u32) {
        self.end_paragraph();
        let blocks = match &mut self.quote {
            Some(q) => &mut q.quote.blocks,
            None => &mut self.blocks,
        };
        if let Some(Block::BlankLines(k)) = blocks.last_mut() {
            *k += n;
        } else {
            blocks.push(Block::BlankLines(n));
        }
    }

    /// 段落でないブロックを足す：引用の中なら引用に、箇条書きの中なら項目の下げだけ字下げした引用に包んで足す。
    fn push_block(&mut self, block: Block) {
        let block = match self.lists.last() {
            Some(l) => Block::Quote(Quote { blocks: vec![block], start_indent: l.total, ..Quote::default() }),
            None => block,
        };
        match &mut self.quote {
            Some(q) => q.quote.blocks.push(block),
            None => self.blocks.push(block),
        }
    }

    fn end_paragraph(&mut self) {
        self.flush_text();
        self.pending_ws = None;
        self.last_char = None;
        let heading = self.heading.take();
        let para_given = self.style.is_some();
        let base = heading.as_ref().map_or_else(
            || {
                let mut s = ParagraphStyle::default();
                s.align = self.align;
                // 表題の欄の段落は、中央そろえで字下げしない。
                if self.quote.as_ref().is_some_and(|q| q.env == QuoteEnv::TitleBlock) {
                    (s.align, s.first_indent) = (Align::Center, Some(Length::default()));
                }
                s
            },
            |(_, h)| h.style,
        );
        // `\para` の引数は読んだときに確かめてある。
        let mut style = match self.style.take() {
            Some((_, arg)) => paragraph_style(&arg, base).unwrap_or(base),
            None => base,
        };
        if std::mem::take(&mut self.noindent) {
            style.first_indent = Some(Length::default());
        }
        // 要素ごとの書体を、段落の既定の書体に当てる。
        let face = match &heading {
            Some((_, h)) => h.inline_style(),
            None => self.base_face.clone().unwrap_or_default(),
        };
        let subtitle = self.subtitle.take();
        let mut inlines = std::mem::take(&mut self.inlines);
        for (i, d) in inlines.iter_mut().zip(std::mem::take(&mut self.styles)) {
            i.style = d.apply(&face);
        }
        let mut spans = std::mem::take(&mut self.spans);
        if !inlines.is_empty() {
            self.paragraphs += 1;
            // 定理・証明の最初の段落：見出しを頭に置き、字下げしない。
            let lead = std::mem::take(&mut self.pending_lead);
            if !lead.is_empty() {
                for s in &mut spans {
                    s.range = s.range.start + lead.len()..s.range.end + lead.len();
                }
                if !para_given {
                    style.first_indent = Some(Length::default());
                }
                inlines.splice(
                    0..0,
                    lead.into_iter().map(|(mut i, d)| {
                        i.style = d.apply(&face);
                        i
                    }),
                );
            }
            // 箇条書きの中の段落：外側の項目の下げを足す。項目の最初の段落はラベルを置き（コアが自分の階層の
            // 下げを足す）、続く段落は自分の階層の下げも足す。
            if let Some(level) = self.lists.last_mut() {
                let label = self.pending_label.take();
                let indent = if label.is_some() { level.outer } else { level.total };
                style.start_indent = add_lengths(style.start_indent, indent).unwrap_or(style.start_indent);
                // 定義リストの項目の最初の段落：一行目を項目の下げの分だけ出し、見出し語を置く。
                if let Some(first) = level.take_hanging() {
                    style.first_indent = Some(first);
                }
                // ラベルを先頭に入れた分、構造の節の番号をずらす。
                let shift = usize::from(label.is_some());
                for s in &mut spans {
                    s.range = s.range.start + shift..s.range.end + shift;
                }
                inlines.splice(0..0, label);
            }
            let paragraph = Paragraph { inlines, style, tabs: std::mem::take(&mut self.tabs), spans };
            if let Some(q) = &mut self.quote {
                q.quote.blocks.push(Block::Paragraph(paragraph));
                return;
            }
            self.blocks.push(match heading {
                None => Block::Paragraph(paragraph),
                Some((level, h)) => {
                    let subtitle = subtitle.map(|mut p| {
                        p.style = h.subtitle_style(p.style);
                        Subtitle { paragraph: p, size: h.subtitle_size(), gap: h.subgap }
                    });
                    Block::Heading(Heading {
                        paragraph,
                        level,
                        size: h.size,
                        lines: h.lines,
                        span: h.span,
                        subtitle,
                        form: h.form,
                        punctuation: h.punct,
                        lines_after_heading: h.afterlines,
                        cut_in_lines: h.textlines,
                        offset: h.offset,
                        contents: h.contents,
                    })
                }
            });
        }
    }
}

impl Builder {
    /// 引用を終える（中が空なら何も足さない）。入れ子なら外の引用に足す。
    fn end_quote(&mut self) {
        self.end_paragraph();
        if let Some(q) = self.quote.take() {
            self.lists = q.lists;
            self.quote = self.outer_quotes.pop();
            if !q.quote.blocks.is_empty() {
                self.push_block(Block::Quote(q.quote));
            }
        }
    }
}

/// 書きかけの扉。中身は `Builder::blocks` の `start` から後ろに積み、`\end{titlepage}` で取り出す。
#[derive(Debug)]
struct OpenTitlePage {
    kind: TitlePageKind,
    folio: bool,
    start: usize,
    /// `\begin{titlepage}[…]` の範囲。
    at: usize,
    end: usize,
}

/// `\begin{titlepage}[kind=…, folio=…]`・`\end{titlepage}` を読む。
fn title_page(sc: &mut Scanner<'_>, b: &mut Builder, end: bool, at: usize) -> Result<(), ParseError> {
    if end {
        if b.title_page.is_none() {
            return Err(ParseError::new(at, sc.pos, "`\\end{titlepage}` に対応する `\\begin{titlepage}` がない"));
        }
        if b.quote.is_some() {
            return Err(ParseError::new(at, sc.pos, "引用を閉じずに扉を閉じた"));
        }
        return b.end_title_page();
    }
    let opts = read_option(sc)?.unwrap_or_default();
    let (kind, folio) = title_page_options(&opts).map_err(|m| ParseError::new(at, sc.pos, m))?;
    if b.quote.is_some() || b.in_note || b.title_page.is_some() {
        return Err(ParseError::new(at, sc.pos, "扉は引用・注・扉の中に置けない"));
    }
    b.end_paragraph();
    b.title_page = Some(OpenTitlePage { kind, folio, start: b.blocks.len(), at, end: sc.pos });
    Ok(())
}

/// 扉の指定：`kind=full|half`（中扉・半扉、既定は中扉）と `folio=true|false`（既定は置かない）。
fn title_page_options(arg: &str) -> Result<(TitlePageKind, bool), String> {
    let (mut kind, mut folio) = (TitlePageKind::Full, false);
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
        match (key, value) {
            ("kind", "full") => kind = TitlePageKind::Full,
            ("kind", "half") => kind = TitlePageKind::Half,
            ("kind", _) => return Err(format!("`kind` は `full`・`half` のどちらか：`{value}`")),
            ("folio", "true") => folio = true,
            ("folio", "false") => folio = false,
            ("folio", _) => return Err(format!("`folio` は `true`・`false` のどちらか：`{value}`")),
            _ => return Err(format!("`titlepage` の知らないキー：`{key}`")),
        }
    }
    Ok((kind, folio))
}

impl Builder {
    /// 扉を終える。中身は見出し・段落・空き行・外部オブジェクト（重ねて描くものを含む）だけ。
    fn end_title_page(&mut self) -> Result<(), ParseError> {
        self.end_paragraph();
        let Some(t) = self.title_page.take() else { return Ok(()) };
        let mut content = Vec::new();
        for block in self.blocks.drain(t.start..) {
            content.push(match block {
                Block::Heading(h) => TitleItem::Heading(h),
                Block::Paragraph(p) => TitleItem::Paragraph(p),
                Block::BlankLines(n) => TitleItem::BlankLines(n),
                Block::Object(o) => TitleItem::Object(o),
                Block::Overlay(o) => TitleItem::Overlay(o),
                _ => {
                    return Err(ParseError::new(
                        t.at,
                        t.end,
                        "扉の中には見出し・段落・空き行・外部オブジェクトだけを書く",
                    ));
                }
            });
        }
        self.blocks.push(Block::TitlePage(TitlePage { content, kind: t.kind, folio: t.folio }));
        Ok(())
    }
}

/// `\begin{code}[…]` の指定を読む：`lang`（言語の名前）、`numbers`（最初の行番号）、`wrap`（`true`・`false`）、
/// `tab`（タブの幅）、`jawidth`（`font`・`double`・`fivethirds`）、`size`、`leading`、`family`、`background`（色の
/// 式）、`keep`（この行数以下なら分けない）、`features`（[`crate::style::parse_features`]。既定の機能の後に当てる）。
fn code_options(arg: &str, b: &Builder) -> Result<(Option<String>, CodeStyle), String> {
    let mut st = CodeStyle::default();
    st.family = b.code_family.clone();
    let mut lang = None;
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
        let count = || value.parse::<u32>().map_err(|_| format!("`{key}` は 0 以上の整数：`{value}`"));
        match key {
            "lang" => lang = Some(value.to_owned()),
            "numbers" => st.line_numbers = Some(count()?),
            "wrap" => {
                st.wrap = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("`wrap` は `true`・`false`：`{value}`")),
                }
            }
            "tab" => st.tab = count()?.max(1),
            "keep" => st.keep_lines = count()?,
            "jawidth" => {
                st.ja_width = match value {
                    "font" => JaWidth::Font,
                    "double" => JaWidth::Double,
                    "fivethirds" => JaWidth::FiveThirds,
                    _ => return Err(format!("`jawidth` は `font`・`double`・`fivethirds`：`{value}`")),
                }
            }
            "size" => st.size = parse_scaled(value)?,
            "leading" => st.leading = Some(parse_length(value)?),
            "family" => st.family = value.to_owned(),
            "background" => st.background = Some(Fill::new(b.colors.parse(value)?)),
            "features" => st.features.extend(crate::style::parse_features(value)?),
            _ => return Err(format!("`code` の知らないキー：`{key}`")),
        }
    }
    Ok((lang, st))
}

/// `\begin{quote}[…]` の指定（`size`・`leading`・`start`・`end`）を読む。既定は JLReq §4.2.4 の後注の例に
/// よる：本文 9 ポイントに対して 8 ポイント、本文の字の大きさの 2 字下げ。行間は基本版面の行間を同じ比で縮める。
fn quote_options(env: QuoteEnv, arg: &str, colors: &ColorTable) -> Result<(Quote, Option<String>), String> {
    let small = Scaled(65536 * 8 / 9);
    let two = Length::Zw(Scaled(2 * 65536));
    let (mut q, mut title) = match env {
        QuoteEnv::Quote => (Quote { size: small, start_indent: two, ..Quote::default() }, None),
        QuoteEnv::Abstract => (
            Quote { size: small, start_indent: two, end_indent: two, span: true, ..Quote::default() },
            Some("要旨".into()),
        ),
        QuoteEnv::TitleBlock => (Quote { span: true, ..Quote::default() }, None),
        QuoteEnv::Framed => (Quote { frame: Some(waritsuke_core::Frame::default()), ..Quote::default() }, None),
    };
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
            "title" if env == QuoteEnv::Abstract => title = Some(crate::object::unquote(value).to_owned()),
            "frame" => {
                q.frame = match value {
                    "true" => Some(q.frame.take().unwrap_or_default()),
                    "false" => None,
                    _ => return Err(format!("`frame` は `true`・`false`：`{value}`")),
                }
            }
            "rule" | "rulecolor" | "background" | "padding" => {
                let f = q.frame.get_or_insert_with(waritsuke_core::Frame::default);
                match key {
                    "rule" if value == "none" => f.rule = None,
                    "rule" => {
                        let color = f.rule.as_ref().map_or(waritsuke_core::Color::BLACK, |r| r.color.clone());
                        f.rule = Some(waritsuke_core::Stroke::new(color, parse_length(value)?));
                    }
                    "rulecolor" => {
                        let width = f.rule.as_ref().map_or(Length::Abs(waritsuke_core::Sp(18647)), |r| r.width);
                        f.rule = Some(waritsuke_core::Stroke::new(colors.parse(value)?, width));
                    }
                    "background" => f.background = Some(Fill::new(colors.parse(value)?)),
                    _ => f.padding = parse_length(value)?,
                }
            }
            "span" => {
                q.span = match value {
                    "all" => true,
                    "column" => false,
                    _ => return Err(format!("`span` は `all`・`column`：`{value}`")),
                }
            }
            _ => return Err(format!("`{}` の知らないキー：`{key}`", env.name())),
        }
    }
    Ok((q, title))
}

/// `\tableofcontents[depth=3, leader=…]`（`leader=none` でリーダーを置かない）。
fn contents_options(arg: &str) -> Result<waritsuke_core::Contents, String> {
    let mut c = waritsuke_core::Contents::default();
    let mut seen = Vec::new();
    for item in crate::object::split_items(arg) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), crate::object::unquote(value.trim()));
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "depth" => {
                c.depth =
                    value.parse().ok().filter(|&d: &u8| d >= 1).ok_or(format!("`depth` は 1 以上の整数：`{value}`"))?
            }
            "leader" if value == "none" => c.leader = None,
            "leader" => {
                let mut chars = value.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch), None) => c.leader = Some(waritsuke_core::Leader::Char(ch)),
                    _ => return Err(format!("`leader` は一字か `none`：`{value}`")),
                }
            }
            _ => return Err(format!("`\\tableofcontents` の知らないキー：`{key}`")),
        }
    }
    Ok(c)
}

/// `\printindex[groups=true, latin=after, gap=1zw, separator=", ", range=–]`。
fn index_options(arg: &str) -> Result<waritsuke_core::IndexSpec, String> {
    let mut s = waritsuke_core::IndexSpec::default();
    let mut seen = Vec::new();
    for item in crate::object::split_items(arg) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, raw) = (key.trim(), value.trim());
        let value = crate::object::unquote(raw);
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "groups" => {
                s.groups = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("`groups` は `true`・`false` のどちらか：`{value}`")),
                }
            }
            "latin" => {
                s.latin_first = match value {
                    "before" => true,
                    "after" => false,
                    _ => return Err(format!("`latin` は `before`・`after` のどちらか：`{value}`")),
                }
            }
            "gap" => s.gap = parse_length(value)?,
            "separator" => s.separator = value.to_owned(),
            "range" => s.range = value.to_owned(),
            _ => return Err(format!("`\\printindex` の知らないキー：`{key}`")),
        }
    }
    Ok(s)
}

/// `\index{読み@表記!読み@表記}`（makeindex と同じ形。`!` で下位の項目、`@` の前が読み。`@` がなければ表記を読みに
/// する）。
fn index_entry(arg: &str) -> Result<waritsuke_core::IndexEntry, String> {
    let mut path = Vec::new();
    for level in arg.split('!') {
        let (key, text) = match level.split_once('@') {
            Some((k, t)) => (k.trim(), t.trim()),
            None => ("", level.trim()),
        };
        if text.is_empty() {
            return Err(format!("索引の項目の表記が空：`{arg}`"));
        }
        path.push(waritsuke_core::IndexTerm { key: key.to_owned(), text: text.to_owned() });
    }
    Ok(waritsuke_core::IndexEntry { path })
}

/// `\separator[lines=1, length=10zw, rule=0.1mm, color=黒]` を読む（`rule=none` で罫を置かない）。
fn separator(arg: &str, colors: &ColorTable) -> Result<waritsuke_core::Separator, String> {
    let mut sep = waritsuke_core::Separator::default();
    let mut seen = Vec::new();
    for item in crate::object::split_items(arg) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if seen.contains(&key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        seen.push(key);
        match key {
            "lines" => {
                sep.lines =
                    value.parse().ok().filter(|&n| n >= 1).ok_or(format!("`lines` は 1 以上の整数：`{value}`"))?
            }
            "length" => sep.length = parse_length(value)?,
            "rule" if value == "none" => sep.rule = None,
            "rule" | "color" => {
                let r = sep.rule.get_or_insert_with(|| {
                    waritsuke_core::Stroke::new(waritsuke_core::Color::BLACK, Length::Abs(waritsuke_core::Sp(18647)))
                });
                if key == "rule" {
                    r.width = parse_length(value)?;
                } else {
                    r.color = colors.parse(value)?;
                }
            }
            _ => return Err(format!("`\\separator` の知らないキー：`{key}`")),
        }
    }
    Ok(sep)
}

/// 引用として組む環境。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuoteEnv {
    /// `quote`：一段の中の、字の小さい、字下げした引用。
    Quote,
    /// `abstract`：論文の要旨。段組では段抜きにし、左右を字下げし、題（既定は「要旨」）を中央に置く。
    Abstract,
    /// `titleblock`：論文の表題・著者・所属の欄。段組では段抜きにし、段落の既定を中央そろえ・字下げなしにする。
    TitleBlock,
    /// `framed`：囲み。本文と同じ大きさで、罫で囲む。
    Framed,
}

impl QuoteEnv {
    fn of(env: &str) -> Option<QuoteEnv> {
        Some(match env {
            "quote" => QuoteEnv::Quote,
            "abstract" => QuoteEnv::Abstract,
            "titleblock" => QuoteEnv::TitleBlock,
            "framed" => QuoteEnv::Framed,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            QuoteEnv::Quote => "quote",
            QuoteEnv::Abstract => "abstract",
            QuoteEnv::TitleBlock => "titleblock",
            QuoteEnv::Framed => "framed",
        }
    }
}

/// 書きかけの引用と、開いた命令の範囲。
#[derive(Debug)]
struct OpenQuote {
    quote: Quote,
    env: QuoteEnv,
    at: usize,
    end: usize,
    /// 引用の外の箇条書き（引用を閉じたら戻す）。
    lists: Vec<ListLevel>,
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
