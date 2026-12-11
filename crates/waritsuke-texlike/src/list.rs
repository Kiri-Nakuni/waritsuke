//! 箇条書き（`\begin{itemize}`・`\begin{enumerate}`・`\begin{description}`・`\item`）：番号を振り、ラベルを作る。

use waritsuke_core::{
    Inline, InlineKind, LabelAlign, LabelContent, LabelPart, Length, ListLabel, Object, Scaled, SourceSpan, Sp, TcyPart,
};

use crate::dimen::parse_length;

/// 長さの和。単位が同じときだけ足せる（0 はどの単位とも足せる）。
pub(crate) fn add_lengths(a: Length, b: Length) -> Result<Length, String> {
    let zero = |l: Length| l == Length::default() || l == Length::Zw(Scaled(0)) || l == Length::Abs(Sp(0));
    match (a, b) {
        _ if zero(a) => Ok(b),
        _ if zero(b) => Ok(a),
        (Length::Zw(x), Length::Zw(y)) => Ok(Length::Zw(Scaled(x.0 + y.0))),
        (Length::Abs(x), Length::Abs(y)) => Ok(Length::Abs(x + y)),
        _ => Err("箇条書きの `width`・`gap`・段落の字下げは、同じ単位（`zw` か絶対の長さ）で書く".into()),
    }
}

/// 開いている箇条書き一つ。
#[derive(Debug, Clone)]
pub(crate) struct ListLevel {
    pub env: &'static str,
    /// `itemize` の印（`None` なら `enumerate`）。
    mark: Option<LabelContent>,
    /// `enumerate` の書式と、次の番号。
    format: String,
    next: u32,
    /// 番号を縦中横にする（`tcy=true`）。
    tcy: bool,
    width: Length,
    gap: Length,
    align: LabelAlign,
    /// 外側の項目の下げの和と、それに自分の `width + gap`（`description` では `width`）を足したもの。
    pub outer: Length,
    pub total: Length,
    /// `description` で、次の段落が項目の最初の段落（見出し語を置き、一行目を `width` だけ出す）。
    hanging: bool,
}

impl ListLevel {
    /// `\begin{itemize}[mark=・, path=…, marklength=1zw, width=1zw, gap=0.5zw, align=start]`、
    /// `\begin{enumerate}[format=1., start=1, tcy=false, width=2zw, gap=0.5zw, align=end]` の選択肢を読む。
    pub fn parse(env: &str, opts: &str, outer: Length, source: SourceSpan) -> Result<ListLevel, String> {
        let itemize = env == "itemize";
        let zw = |k: i32| Length::Zw(Scaled(k));
        if env == "description" {
            return Self::description(opts, outer);
        }
        let mut l = ListLevel {
            env: if itemize { "itemize" } else { "enumerate" },
            mark: None,
            format: "1.".into(),
            next: 1,
            tcy: false,
            width: if itemize { zw(65536) } else { zw(2 * 65536) },
            gap: zw(32768),
            align: if itemize { LabelAlign::Start } else { LabelAlign::End },
            outer,
            total: outer,
            hanging: false,
        };
        let (mut mark, mut path, mut marklength) = (None, None, None);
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
            match (key, itemize) {
                ("width", _) => l.width = parse_length(value)?,
                ("gap", _) => l.gap = parse_length(value)?,
                ("align", _) => {
                    l.align = match value {
                        "start" => LabelAlign::Start,
                        "end" => LabelAlign::End,
                        _ => return Err(format!("`align` は `start`・`end` のどちらか：`{value}`")),
                    }
                }
                ("mark", true) => mark = Some(value.to_string()),
                ("path", true) => path = Some(value.to_string()),
                ("marklength", true) => marklength = Some(parse_length(value)?),
                ("format", false) => {
                    if !value.chars().any(|c| waritsuke_core::NUMBER_TOKENS.contains(&c)) {
                        return Err(format!("`format` に番号の字（1・a・A・i・I・一・①）がない：`{value}`"));
                    }
                    l.format = value.to_string();
                }
                ("tcy", false) => {
                    l.tcy = match value {
                        "true" => true,
                        "false" => false,
                        _ => return Err(format!("`tcy` は `true`・`false` のどちらか：`{value}`")),
                    }
                }
                ("start", false) => {
                    l.next = value.parse().map_err(|_| format!("`start` は 0 以上の整数：`{value}`"))?;
                }
                _ => return Err(format!("`{env}` の知らないキー：`{key}`")),
            }
        }
        if itemize {
            l.mark = Some(match (mark, path) {
                (Some(_), Some(_)) => return Err("`mark` と `path` は一緒に書けない".into()),
                (_, Some(key)) => LabelContent::Object {
                    object: Object { key, source, ..Object::default() },
                    length: marklength.unwrap_or(zw(65536)),
                },
                (Some(_), None) | (None, None) if marklength.is_some() => {
                    return Err("`marklength` は `path` と一緒に書く".into());
                }
                (Some(m), None) => plain(m),
                (None, None) => plain("・".into()),
            });
        }
        l.total = add_lengths(outer, add_lengths(l.width, l.gap)?)?;
        Ok(l)
    }

    /// `\begin{description}[width=2zw, gap=1zw]`：見出し語を太字で段落の先頭に置き、`gap` の空きを置いて説明を
    /// 続ける。項目の二行目と続く段落は `width` だけ下げる（一行目は見出し語の分だけ出す）。
    fn description(opts: &str, outer: Length) -> Result<ListLevel, String> {
        let zw = |k: i32| Length::Zw(Scaled(k));
        let (mut width, mut gap) = (zw(2 * 65536), zw(65536));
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
                "width" => width = parse_length(value)?,
                "gap" => gap = parse_length(value)?,
                _ => return Err(format!("`description` の知らないキー：`{key}`")),
            }
        }
        Ok(ListLevel {
            env: "description",
            mark: None,
            format: String::new(),
            next: 0,
            tcy: false,
            width,
            gap,
            align: LabelAlign::Start,
            outer,
            total: add_lengths(outer, width)?,
            hanging: false,
        })
    }

    /// `description` か。
    pub fn is_description(&self) -> bool {
        self.env == "description"
    }

    /// `description` の項目を始める：見出し語の後ろの空き。
    pub fn start_term(&mut self) -> Length {
        self.hanging = true;
        self.gap
    }

    /// `description` の項目の最初の段落なら、一行目の字下げ（`width` だけ出す）。
    pub fn take_hanging(&mut self) -> Option<Length> {
        std::mem::take(&mut self.hanging).then(|| match self.width {
            Length::Zw(Scaled(k)) => Length::Zw(Scaled(-k)),
            Length::Abs(Sp(k)) => Length::Abs(Sp(-k)),
            other => other,
        })
    }

    /// 次の項目のラベル。`text` は `\item[…]` の上書き（番号を進めない）。
    pub fn label(&mut self, text: Option<Vec<LabelPart>>, source: SourceSpan) -> Inline {
        let content = match (text, &self.mark) {
            (Some(parts), _) => LabelContent::Text(parts),
            (None, Some(m)) => m.clone(),
            (None, None) => {
                let n = self.next;
                self.next = self.next.saturating_add(1);
                let (before, mut number, mut after) = waritsuke_core::format_number(&self.format, n);
                // 縦中横の番号の直後のピリオド（半角・全角）は、番号と一緒に縦中横にする。
                if self.tcy
                    && let Some(rest) = after.strip_prefix('.').or_else(|| after.strip_prefix('．'))
                {
                    number.push('.');
                    after = rest;
                }
                let text = |t: &str| LabelPart::Plain(TcyPart::Text(t.into()));
                let number = if self.tcy {
                    LabelPart::TateChuYoko(vec![TcyPart::Text(number)])
                } else {
                    LabelPart::Plain(TcyPart::Text(number))
                };
                let parts = [text(before), number, text(after)];
                LabelContent::Text(parts.into_iter().filter(|p| !p.text().is_empty()).collect())
            }
        };
        let label = ListLabel { content, width: self.width, gap: self.gap, align: self.align };
        Inline::new(InlineKind::ListLabel(label), source)
    }
}

/// 文字列だけのラベル。
fn plain(t: String) -> LabelContent {
    LabelContent::Text(vec![LabelPart::Plain(TcyPart::Text(t))])
}
