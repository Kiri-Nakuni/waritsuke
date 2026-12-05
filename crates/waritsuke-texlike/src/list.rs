//! 箇条書き（`\begin{itemize}`・`\begin{enumerate}`・`\item`）：番号を振り、ラベルを作る。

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
    /// 外側の項目の下げの和と、それに自分の `width + gap` を足したもの。
    pub outer: Length,
    pub total: Length,
}

impl ListLevel {
    /// `\begin{itemize}[mark=・, path=…, marklength=1zw, width=1zw, gap=0.5zw, align=start]`、
    /// `\begin{enumerate}[format=1., start=1, tcy=false, width=2zw, gap=0.5zw, align=end]` の選択肢を読む。
    pub fn parse(env: &str, opts: &str, outer: Length, source: SourceSpan) -> Result<ListLevel, String> {
        let itemize = env == "itemize";
        let zw = |k: i32| Length::Zw(Scaled(k));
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
                    if !value.chars().any(|c| NUMBER_TOKENS.contains(&c)) {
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

    /// 次の項目のラベル。`text` は `\item[…]` の上書き（番号を進めない）。
    pub fn label(&mut self, text: Option<Vec<LabelPart>>, source: SourceSpan) -> Inline {
        let content = match (text, &self.mark) {
            (Some(parts), _) => LabelContent::Text(parts),
            (None, Some(m)) => m.clone(),
            (None, None) => {
                let n = self.next;
                self.next += 1;
                let (before, mut number, mut after) = format_parts(&self.format, n);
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

/// 番号の書式の、番号に替える字。
const NUMBER_TOKENS: [char; 7] = ['1', 'a', 'A', 'i', 'I', '一', '①'];

/// 文字列だけのラベル。
fn plain(t: String) -> LabelContent {
    LabelContent::Text(vec![LabelPart::Plain(TcyPart::Text(t))])
}

/// 書式の最初の番号の字を、その種類の `n` に替える（[`format_parts`] をつないだもの）。
#[cfg(test)]
fn format_number(format: &str, n: u32) -> String {
    let (a, b, c) = format_parts(format, n);
    format!("{a}{b}{c}")
}

/// 書式を、番号の前・番号・番号の後ろに分ける。番号の字は、その種類の `n` に替える（1：算用数字、a・A：欧字、i・I：ローマ数字、一：漢数字、
/// ①：丸数字（1〜50、ほかは算用数字））。
fn format_parts(format: &str, n: u32) -> (&str, String, &str) {
    let Some((at, token)) = format.char_indices().find(|(_, c)| NUMBER_TOKENS.contains(c)) else {
        return (format, String::new(), "");
    };
    let number = match token {
        'a' | 'A' => {
            let base = if token == 'a' { b'a' } else { b'A' };
            let mut k = n;
            let mut out = Vec::new();
            while k > 0 {
                k -= 1;
                out.push((base + (k % 26) as u8) as char);
                k /= 26;
            }
            out.iter().rev().collect()
        }
        'i' | 'I' => {
            const TABLE: [(u32, &str); 13] = [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut k = n;
            let mut out = String::new();
            for (v, s) in TABLE {
                while k >= v {
                    out.push_str(s);
                    k -= v;
                }
            }
            if token == 'I' { out.to_uppercase() } else { out }
        }
        '一' => kanji(n),
        '①' => {
            let c = match n {
                1..=20 => char::from_u32(0x2460 + n - 1),
                21..=35 => char::from_u32(0x3251 + n - 21),
                36..=50 => char::from_u32(0x32B1 + n - 36),
                _ => None,
            };
            c.map_or_else(|| n.to_string(), String::from)
        }
        _ => n.to_string(),
    };
    (&format[..at], number, &format[at + token.len_utf8()..])
}

/// 漢数字（99 までは「二十三」、100 以上は位取りの「一〇三」）。
fn kanji(n: u32) -> String {
    const D: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if n >= 100 {
        return n.to_string().chars().map(|c| D[c.to_digit(10).unwrap_or(0) as usize]).collect();
    }
    let (tens, ones) = (n / 10, n % 10);
    let mut out = String::new();
    if tens > 1 {
        out.push_str(D[tens as usize]);
    }
    if tens > 0 {
        out.push('十');
    }
    if ones > 0 || n == 0 {
        out.push_str(D[ones as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::format_number;

    #[test]
    fn numbers() {
        let f = |fmt, n| format_number(fmt, n);
        assert_eq!(
            [f("1.", 12), f("(a)", 28), f("I.", 14), f("第一", 23), f("①", 21)],
            ["12.", "(ab)", "XIV.", "第二十三", "㉑"]
        );
    }
}
