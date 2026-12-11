//! 定理の類（`\newtheorem`・`\begin{…}`）と証明（`\begin{proof}`）：段落の頭に見出し（「定理 1」）を置き、
//! 証明の終わりに印（既定は □）を行末にそろえて置く。

use waritsuke_core::{Block, Inline, InlineKind, Length, Scaled, SourceSpan};

use super::{Builder, ParseError, Scanner, counter_name, read_arg, read_option, span};
use crate::style::StyleDelta;

/// `\newtheorem` で決めた環境。
#[derive(Clone, Debug)]
pub(super) struct TheoremDef {
    env: String,
    /// 見出しの語（「定理」）。
    title: String,
    /// 番号のカウンタと、その親（番号の前に「親の値.」を付ける）。番号なしなら `None`。
    counter: Option<(String, Option<String>)>,
    format: String,
}

/// 開いている定理・証明。
#[derive(Debug)]
pub(super) struct OpenTheorem {
    pub env: String,
    /// 証明の終わりの印（定理なら `None`）。
    mark: Option<String>,
    pub at: usize,
    pub end: usize,
}

/// `\newtheorem[counter=…, parent=…, format=1, numbered=true]{env}{見出し}` を読む。
pub(super) fn new_theorem(sc: &mut Scanner<'_>, b: &mut Builder, at: usize) -> Result<(), ParseError> {
    let opts = read_option(sc)?.unwrap_or_default();
    let env = counter_name(sc)?;
    let title = read_arg(sc, false)?.pieces.concat().trim().to_owned();
    let err = |m: String| ParseError::new(at, sc.pos, m);
    if matches!(
        env.as_str(),
        "proof"
            | "quote"
            | "abstract"
            | "titleblock"
            | "titlepage"
            | "itemize"
            | "enumerate"
            | "keep"
            | "special"
            | "code"
            | "table"
            | "thebibliography"
    ) || b.theorems.iter().any(|t| t.env == env)
    {
        return Err(err(format!("環境 `{env}` はもうある")));
    }
    if title.is_empty() {
        return Err(err("見出しの語が空".into()));
    }
    let (mut shared, mut parent, mut format, mut numbered) = (None, None, "1".to_owned(), true);
    let mut seen = Vec::new();
    for item in crate::object::split_items(&opts) {
        let Some((k, v)) = item.split_once('=') else {
            return Err(err(format!("`キー=値` の形でない：`{item}`")));
        };
        let (k, v) = (k.trim(), crate::object::unquote(v.trim()));
        if seen.contains(&k) || v.is_empty() {
            return Err(err(format!("不正な指定：`{item}`")));
        }
        seen.push(k);
        match k {
            "counter" => shared = Some(v.to_owned()),
            "parent" => parent = Some(v.to_owned()),
            "format" => {
                if !v.chars().any(|c| waritsuke_core::NUMBER_TOKENS.contains(&c)) {
                    return Err(err(format!("`format` に番号の字（1・a・A・i・I・一・①）がない：`{v}`")));
                }
                format = v.to_owned();
            }
            "numbered" => {
                numbered = match v {
                    "true" => true,
                    "false" => false,
                    _ => return Err(err(format!("`numbered` は `true`・`false`：`{v}`"))),
                }
            }
            _ => return Err(err(format!("`\\newtheorem` の知らないキー：`{k}`"))),
        }
    }
    if shared.is_some() && (parent.is_some() || !numbered) {
        return Err(err("`counter` は `parent`・`numbered=false` と一緒に書けない".into()));
    }
    let counter = match (shared, numbered) {
        // 番号を共有する：共有先の定理の親も引き継ぐ。
        (Some(c), _) => {
            let parent = b
                .theorems
                .iter()
                .find_map(|t| t.counter.as_ref().filter(|(n, _)| *n == c))
                .and_then(|(_, p)| p.clone());
            Some((c, parent))
        }
        (None, true) => {
            b.counters.push(waritsuke_core::CounterDef::new(env.clone(), parent.clone()));
            Some((env.clone(), parent))
        }
        (None, false) => None,
    };
    b.theorems.push(TheoremDef { env, title, counter, format });
    Ok(())
}

/// `\begin{env}[title=…, label=…]`・`\begin{proof}[title=…, mark=□]`・`\end{env}`（`env` は `proof` か定理の
/// 環境）。`env` が違えば `Ok(false)`。
pub(super) fn environment(
    sc: &mut Scanner<'_>,
    b: &mut Builder,
    env: &str,
    end: bool,
    at: usize,
) -> Result<bool, ParseError> {
    let def = b.theorems.iter().find(|t| t.env == env).cloned();
    if env != "proof" && def.is_none() {
        return Ok(false);
    }
    if end {
        if b.theorem.as_ref().is_none_or(|t| t.env != env) {
            return Err(ParseError::new(at, sc.pos, format!("`\\end{{{env}}}` に対応する `\\begin{{{env}}}` がない")));
        }
        let t = b.theorem.take().expect("確かめた");
        if let Some(mark) = t.mark.filter(|m| !m.is_empty()) {
            end_mark(b, mark, span(at, sc.pos));
        }
        b.end_paragraph();
        b.pending_lead.clear();
        return Ok(true);
    }
    let opts = read_option(sc)?.unwrap_or_default();
    if b.quote.is_some() || b.in_note || b.title_page.is_some() || b.theorem.is_some() {
        return Err(ParseError::new(at, sc.pos, "定理・証明は引用・注・扉・定理の中に置けない"));
    }
    let (mut note, mut label, mut mark) = (None, None, None);
    for item in crate::object::split_items(&opts) {
        let Some((k, v)) = item.split_once('=') else {
            return Err(ParseError::new(at, sc.pos, format!("`キー=値` の形でない：`{item}`")));
        };
        let v = crate::object::unquote(v.trim()).to_owned();
        match k.trim() {
            "title" if note.is_none() => note = Some(v),
            "mark" if mark.is_none() && def.is_none() => mark = Some(v),
            "label" if label.is_none() && def.as_ref().is_some_and(|d| d.counter.is_some()) && !v.is_empty() => {
                label = Some(v)
            }
            _ => return Err(ParseError::new(at, sc.pos, format!("不正な指定：`{item}`"))),
        }
    }
    b.end_paragraph();
    let source = span(at, sc.pos);
    let bold = StyleDelta::shorthand("textbf").expect("太字");
    let plain = StyleDelta::default();
    let mut lead = Vec::new();
    let mut push = |kind, style: &StyleDelta| lead.push((Inline::new(kind, source), style.clone()));
    match &def {
        // 証明：「証明」、注記があれば「（注記）」に替える（「定理 1 の証明」など）。
        None => push(InlineKind::Text(note.clone().unwrap_or_else(|| "証明".into())), &bold),
        Some(d) => {
            push(InlineKind::Text(d.title.clone()), &bold);
            if let Some((counter, parent)) = &d.counter {
                push(InlineKind::Step { counter: counter.clone(), label }, &plain);
                if let Some(p) = parent {
                    push(counter_text(p, "1"), &bold);
                    push(InlineKind::Text(".".into()), &bold);
                }
                push(counter_text(counter, &d.format), &bold);
            }
            if let Some(n) = note.as_ref().filter(|n| !n.is_empty()) {
                push(InlineKind::Text(format!("（{n}）")), &plain);
            }
        }
    }
    push(InlineKind::Kern(Length::Zw(Scaled::ONE)), &plain);
    b.pending_lead = lead;
    let mark = def.is_none().then(|| mark.unwrap_or_else(|| "□".into()));
    b.theorem = Some(OpenTheorem { env: env.to_owned(), mark, at, end: sc.pos });
    Ok(true)
}

fn counter_text(counter: &str, format: &str) -> InlineKind {
    InlineKind::Counter(waritsuke_core::CounterText {
        counter: counter.into(),
        format: format.into(),
        text: None,
        tcy: false,
    })
}

/// 証明の終わりの印：最後の段落の末尾に、全角の空きを挟んで行末にそろえて置く。
fn end_mark(b: &mut Builder, mark: String, source: SourceSpan) {
    let kinds = [InlineKind::Kern(Length::Zw(Scaled::ONE)), InlineKind::Fill, InlineKind::Text(mark)];
    if !b.paragraph_is_empty() {
        for k in kinds {
            b.inlines.push(Inline::new(k, source));
            b.styles.push(StyleDelta::default());
        }
        return;
    }
    // 空行の後ろで閉じた：直前の段落に足す。
    if let Some(Block::Paragraph(p)) = b.blocks.last_mut() {
        let face = b.base_face.clone().unwrap_or_default();
        p.inlines.extend(kinds.into_iter().map(|k| {
            let mut i = Inline::new(k, source);
            i.style = face.clone();
            i
        }));
    }
}
