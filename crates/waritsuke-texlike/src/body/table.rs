//! 表の環境：`\begin{table}[…]` 〜 `\end{table}`。
//!
//! - 行は `\\` で、こまは `&` で区切る。行の前の `\hline` は本体の行のまとまりを区切る（まとまりの間に罫を引く）。
//! - 指定：`cols="l c r"`（列ごとのそろえ。`l`・`c`・`r`・`j`（均等割り）・`.`（小数点でそろえる）・`n`（数値）、
//!   幅は `p{長さ}`（決めた幅）・`x{比}`（残りを比で分ける）を後ろに付ける。前に `h` を付けた列はヘッダー列）、
//!   `head=1`・`foot=0`（ヘッダー行・フッター行の数）、`caption=…`・`captionside=before`（既定）・`captiongap=…`、
//!   `rules=default`・`grid`・`none`、`size=0.8`、`leading=…`、`place=split`（既定）・`keep`・`here`・`top`・`bottom`・
//!   `topbottom`・`page`、`dir=tate`・`yoko`、`snap=false`、`repeathead=always`、`groupevery=5`。
//! - こま：`\cell[cols=2, rows=2, align=c, valign=top, dir=tate, diag=down, bg=色]{中身}`（`valign` は
//!   `top`・`center`・`bottom`、`diag` は `down`（`╲`）・`up`（`╱`））、`\corner{列の見出し}{行の見出し}`（隅のこま）。
//!   中身は本文と同じに書け、空行で段落を分ける。引用・コードブロック・入れ子の表（`\begin{table}`）も書ける。

use waritsuke_core::{
    CellAlign, CellVAlign, ColumnWidth, Corner, Float, FloatArea, Table, TableCell, TableColumn, TablePlacement,
    TableRow, TableRule, TableRules,
};

use super::*;

/// `\begin{table}` の後ろ（`sc.pos` は指定の `[` の前）から `\end{table}` までを読み、表を足す。
pub(super) fn table(
    sc: &mut Scanner<'_>,
    b: &mut Builder,
    at: usize,
    errors: &mut Vec<ParseError>,
) -> Result<(), ParseError> {
    let options_start = sc.pos + 1;
    let options = read_option(sc)?.unwrap_or_default();
    let Some(to) = matching_end(sc.src, sc.pos) else {
        return Err(ParseError::new(at, sc.pos, "`\\begin{table}` に対応する `\\end{table}` がない"));
    };
    let from = sc.pos;
    sc.pos = to + END.len();
    let mut spec = Spec::parse(&options, options_start).map_err(|m| ParseError::new(at, from, m))?;
    // 行とこまの区切り。
    let mut rows: Vec<(bool, Vec<(usize, usize)>)> = Vec::new();
    for (start, end) in split(sc.src, from, to, Sep::Row) {
        let mut text = sc.src[start..end].trim_start();
        let mut start = end - text.len();
        let mut hline = false;
        while let Some(rest) = text.strip_prefix("\\hline") {
            hline = true;
            text = rest.trim_start();
            start = end - text.len();
        }
        if text.trim().is_empty() {
            if hline && let Some(last) = rows.last_mut() {
                // 最後の行の後ろの `\hline` は何もしない。
                let _ = last;
            }
            if hline {
                rows.push((true, Vec::new()));
            }
            continue;
        }
        let cells = split(sc.src, start, end, Sep::Cell).collect();
        rows.push((hline, cells));
    }
    // 行の前の `\hline` だけの行は、次の行の区切りにする。
    let mut merged: Vec<(bool, Vec<(usize, usize)>)> = Vec::new();
    let mut pending = false;
    for (hline, cells) in rows {
        if cells.is_empty() {
            pending |= hline;
            continue;
        }
        merged.push((hline || pending, cells));
        pending = false;
    }
    let mut table_rows = Vec::with_capacity(merged.len());
    for (hline, cells) in &merged {
        let mut out = Vec::with_capacity(cells.len());
        for &(start, end) in cells {
            out.push(cell(sc.src, start, end, b, errors)?);
        }
        table_rows.push((*hline, TableRow::new(out)));
    }
    if spec.columns.is_empty() {
        let n = table_rows.iter().map(|(_, r)| r.cells.iter().map(|c| c.col_span.max(1) as usize).sum::<usize>()).max();
        spec.columns = vec![TableColumn::default(); n.unwrap_or(0)];
    }
    let n = table_rows.len();
    let head = spec.head.min(n);
    let foot = spec.foot.min(n - head);
    let mut rest = table_rows.into_iter();
    let head_rows: Vec<TableRow> = rest.by_ref().take(head).map(|(_, r)| r).collect();
    let mut body: Vec<Vec<TableRow>> = Vec::new();
    for (hline, r) in rest.by_ref().take(n - head - foot) {
        match body.last_mut() {
            Some(g) if !hline => g.push(r),
            _ => body.push(vec![r]),
        }
    }
    let foot_rows: Vec<TableRow> = rest.map(|(_, r)| r).collect();
    let mut t = Table::new(spec.columns, head_rows, body);
    t.foot = foot_rows;
    t.style = spec.style;
    t.placement = spec.placement;
    if let Some(range) = spec.caption {
        let paragraph = paragraph_in(sc.src, range, b, errors).map_err(|m| ParseError::new(at, from, m))?;
        let mut c = waritsuke_core::Caption::new(paragraph);
        c.side = spec.caption_side;
        c.gap = spec.caption_gap;
        t.caption = Some(c);
    }
    b.end_paragraph();
    b.push_block(Block::Table(Box::new(t)));
    Ok(())
}

const BEGIN: &str = "\\begin{table}";
const END: &str = "\\end{table}";
pub(super) const CODE_BEGIN: &str = "\\begin{code}";
pub(super) const CODE_END: &str = "\\end{code}";

/// `src[from..]` の、入れ子の `\begin{table}` と組にして残る最初の `\end{table}` の位置。コードブロックの中身は
/// 読み飛ばす（[`split`] と同じ）。
fn matching_end(src: &str, from: usize) -> Option<usize> {
    let (mut depth, mut i) = (0usize, from);
    let bytes = src.as_bytes();
    while i < src.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with(CODE_BEGIN) {
            i += rest.find(CODE_END)? + CODE_END.len();
        } else if rest.starts_with(BEGIN) {
            depth += 1;
            i += BEGIN.len();
        } else if rest.starts_with(END) {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
            i += END.len();
        } else {
            // エスケープ・命令の名前の一字目を飛ばす。
            i += 1;
            if i < src.len() {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    None
}

/// 区切りの種類。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sep {
    Row,
    Cell,
}

/// `src[from..to]` を、括弧の外の区切り（行は `\\`、こまは `&`）で分けた範囲。コードブロック・入れ子の表の
/// 中では分けない。
fn split(src: &str, from: usize, to: usize, sep: Sep) -> impl Iterator<Item = (usize, usize)> {
    let mut out = Vec::new();
    let (mut start, mut depth, mut i) = (from, 0usize, from);
    let bytes = src.as_bytes();
    while i < to {
        match bytes[i] {
            b'\\' if src[i..to].starts_with(CODE_BEGIN) => {
                i = src[i..to].find(CODE_END).map_or(to, |k| i + k + CODE_END.len());
                continue;
            }
            b'\\' if src[i..to].starts_with(BEGIN) => {
                i = matching_end(&src[..to], i + BEGIN.len()).map_or(to, |e| e + END.len());
                continue;
            }
            b'\\' if sep == Sep::Row && depth == 0 && bytes.get(i + 1) == Some(&b'\\') => {
                out.push((start, i));
                i += 2;
                start = i;
                continue;
            }
            b'\\' => {
                // エスケープ・命令の名前の一字目を飛ばす。
                i += 1;
                if i < to {
                    i += src[i..].chars().next().map_or(1, char::len_utf8);
                }
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'&' if sep == Sep::Cell && depth == 0 => {
                out.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push((start, to));
    out.into_iter()
}

/// 範囲 `src[range]` を本文として読んだブロック。
fn blocks_in(src: &str, (from, to): (usize, usize), b: &mut Builder, errors: &mut Vec<ParseError>) -> Vec<Block> {
    let mut inner = Scanner { src: &src[..to], pos: from };
    let mut nb = Builder {
        align: b.align,
        levels: b.levels.clone(),
        colors: b.colors.clone(),
        code_family: b.code_family.clone(),
        bib: b.bib.clone(),
        ..Builder::default()
    };
    run(&mut inner, &mut nb, errors);
    nb.end_paragraph();
    while nb.quote.is_some() {
        nb.end_quote();
    }
    b.counters.append(&mut nb.counters);
    nb.blocks
}

/// 範囲 `src[range]` を段落一つとして読む。
fn paragraph_in(
    src: &str,
    range: std::ops::Range<usize>,
    b: &mut Builder,
    errors: &mut Vec<ParseError>,
) -> Result<Paragraph, String> {
    let mut blocks = blocks_in(src, (range.start, range.end), b, errors).into_iter();
    match (blocks.next(), blocks.next()) {
        (Some(Block::Paragraph(p)), None) => Ok(p),
        (None, None) => Ok(Paragraph::default()),
        _ => Err("キャプション・隅の見出しは段落一つ".into()),
    }
}

/// こまを読む：`\cell[…]{中身}`・`\corner{…}{…}`・そのままの中身。
fn cell(
    src: &str,
    start: usize,
    end: usize,
    b: &mut Builder,
    errors: &mut Vec<ParseError>,
) -> Result<TableCell, ParseError> {
    let text = &src[start..end];
    let lead = text.len() - text.trim_start().len();
    let at = start + lead;
    let rest = &src[at..end];
    let mut sc = Scanner { src: &src[..end], pos: at };
    if rest.starts_with("\\corner") && !rest[7..].starts_with(|c: char| c.is_alphabetic()) {
        sc.pos += 7;
        let columns = balanced_arg(&mut sc)?;
        let rows = balanced_arg(&mut sc)?;
        let mut c = TableCell::new(Vec::new());
        let columns = paragraph_in(src, columns.0..columns.1, b, errors).map_err(|m| ParseError::new(at, sc.pos, m))?;
        let rows = paragraph_in(src, rows.0..rows.1, b, errors).map_err(|m| ParseError::new(at, sc.pos, m))?;
        c.corner = Some(Corner::new(columns, rows));
        return Ok(c);
    }
    if rest.starts_with("\\cell") && !rest[5..].starts_with(|c: char| c.is_alphabetic()) {
        sc.pos += 5;
        let opts = read_option(&mut sc)?.unwrap_or_default();
        let (from, to) = balanced_arg(&mut sc)?;
        let mut c = TableCell::new(blocks_in(src, (from, to), b, errors));
        cell_options(&mut c, &opts, b).map_err(|m| ParseError::new(at, sc.pos, m))?;
        return Ok(c);
    }
    Ok(TableCell::new(blocks_in(src, (start, end), b, errors)))
}

fn cell_options(c: &mut TableCell, arg: &str, b: &Builder) -> Result<(), String> {
    for (key, value) in pairs(arg)? {
        let count = || match value.parse::<u32>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(format!("`{key}` は 1 以上の整数：`{value}`")),
        };
        match key {
            "cols" => c.col_span = count()?,
            "rows" => c.row_span = count()?,
            "align" => c.align = Some(align(value)?),
            "valign" => {
                c.v_align = match value {
                    "top" => CellVAlign::Start,
                    "center" => CellVAlign::Center,
                    "bottom" => CellVAlign::End,
                    _ => return Err(format!("`valign` は `top`・`center`・`bottom`：`{value}`")),
                }
            }
            "dir" => c.direction = Some(direction(value)?),
            "diag" => match value {
                "down" => c.rules.down = Some(TableRule::THIN),
                "up" => c.rules.up = Some(TableRule::THIN),
                _ => return Err(format!("`diag` は `down`・`up`：`{value}`")),
            },
            "bg" => c.background = Some(Fill::new(b.colors.parse(value)?)),
            _ => return Err(format!("`\\cell` の知らないキー：`{key}`")),
        }
    }
    Ok(())
}

/// `キー=値` の並び（同じキーは二度書けない）。
fn pairs(arg: &str) -> Result<Vec<(&str, &str)>, String> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for item in crate::object::split_items(arg) {
        let Some((key, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (key, value) = (key.trim(), value.trim());
        if out.iter().any(|(k, _)| *k == key) {
            return Err(format!("`{key}` が二度指定された"));
        }
        out.push((key, value));
    }
    Ok(out)
}

fn align(value: &str) -> Result<CellAlign, String> {
    Ok(match value {
        "l" | "start" => CellAlign::Start,
        "c" | "center" => CellAlign::Center,
        "r" | "end" => CellAlign::End,
        "j" | "distribute" => CellAlign::Distribute,
        "n" | "figures" => CellAlign::Figures,
        "." => CellAlign::Char('.'),
        _ => return Err(format!("そろえは `l`・`c`・`r`・`j`・`n`・`.`：`{value}`")),
    })
}

fn direction(value: &str) -> Result<waritsuke_core::Direction, String> {
    match value {
        "tate" => Ok(waritsuke_core::Direction::Tate),
        "yoko" => Ok(waritsuke_core::Direction::Yoko),
        _ => Err(format!("組方向は `tate`・`yoko`：`{value}`")),
    }
}

/// 表の指定。
struct Spec {
    columns: Vec<TableColumn>,
    head: usize,
    foot: usize,
    caption: Option<std::ops::Range<usize>>,
    caption_side: waritsuke_core::CaptionSide,
    caption_gap: Length,
    style: waritsuke_core::TableStyle,
    placement: TablePlacement,
}

impl Spec {
    /// 指定 `arg`（原稿の `start` から）を読む。
    fn parse(arg: &str, start: usize) -> Result<Spec, String> {
        let mut spec = Spec {
            columns: Vec::new(),
            head: 1,
            foot: 0,
            caption: None,
            caption_side: waritsuke_core::CaptionSide::Before,
            caption_gap: Length::default(),
            style: waritsuke_core::TableStyle::default(),
            placement: TablePlacement::Split,
        };
        for (key, value) in pairs(arg)? {
            let count = || value.parse::<usize>().map_err(|_| format!("`{key}` は 0 以上の整数：`{value}`"));
            match key {
                "cols" => spec.columns = columns(crate::object::unquote(value))?,
                "head" => spec.head = count()?,
                "foot" => spec.foot = count()?,
                "caption" => {
                    let v = crate::object::unquote(value);
                    let from = start + (v.as_ptr() as usize - arg.as_ptr() as usize);
                    spec.caption = Some(from..from + v.len());
                }
                "captionside" => {
                    spec.caption_side = match value {
                        "before" => waritsuke_core::CaptionSide::Before,
                        "after" => waritsuke_core::CaptionSide::After,
                        _ => return Err(format!("キャプションの側は before・after のどちらか：`{value}`")),
                    }
                }
                "captiongap" => spec.caption_gap = parse_length(value)?,
                "rules" => {
                    spec.style.rules = match value {
                        "default" => TableRules::default(),
                        "grid" => TableRules::grid(),
                        "none" => TableRules::none(),
                        _ => return Err(format!("`rules` は `default`・`grid`・`none`：`{value}`")),
                    }
                }
                "size" => spec.style.size = parse_scaled(value)?,
                "leading" => spec.style.leading = Some(parse_length(value)?),
                "dir" => spec.style.direction = Some(direction(value)?),
                "snap" => {
                    spec.style.snap = match value {
                        "true" => true,
                        "false" => false,
                        _ => return Err(format!("`snap` は `true`・`false`：`{value}`")),
                    }
                }
                "repeathead" => {
                    spec.style.repeat_head_always = match value {
                        "always" => true,
                        "verso" => false,
                        _ => return Err(format!("`repeathead` は `always`・`verso`：`{value}`")),
                    }
                }
                "groupevery" => spec.style.group_every = Some(count()? as u32),
                "place" => {
                    let float = |area| TablePlacement::Float(Float { area, ..Float::default() });
                    spec.placement = match value {
                        "split" => TablePlacement::Split,
                        "keep" => TablePlacement::Keep,
                        "here" => float(FloatArea::Here),
                        "top" => float(FloatArea::Top),
                        "bottom" => float(FloatArea::Bottom),
                        "topbottom" => float(FloatArea::TopOrBottom),
                        "page" => float(FloatArea::Page),
                        _ => {
                            return Err(format!(
                                "`place` は `split`・`keep`・`here`・`top`・`bottom`・`topbottom`・`page`：`{value}`"
                            ));
                        }
                    }
                }
                _ => return Err(format!("`table` の知らないキー：`{key}`")),
            }
        }
        Ok(spec)
    }
}

/// 列の指定（`h` を前に付けた列はヘッダー列、`p{長さ}`・`x{比}` は幅）。
fn columns(spec: &str) -> Result<Vec<TableColumn>, String> {
    let mut out = Vec::new();
    let mut chars = spec.char_indices().peekable();
    let mut header = false;
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == 'h' {
            header = true;
            continue;
        }
        let mut braced = || -> Result<Option<&str>, String> {
            if chars.peek().map(|&(_, c)| c) != Some('{') {
                return Ok(None);
            }
            let (open, _) = chars.next().expect("ある");
            let close = spec[open..].find('}').ok_or_else(|| format!("列の指定の `{{` に `}}` がない：`{spec}`"))?;
            while chars.peek().is_some_and(|&(k, _)| k <= open + close) {
                chars.next();
            }
            Ok(Some(&spec[open + 1..open + close]))
        };
        let mut col = match c {
            'p' => {
                let len = braced()?.ok_or("`p` の後ろに `{長さ}` がない")?;
                let mut c = TableColumn::default();
                c.width = ColumnWidth::Fixed(parse_length(len)?);
                c
            }
            'x' => {
                let ratio = match braced()? {
                    Some(r) => r.trim().parse::<u32>().map_err(|_| format!("`x` の比は整数：`{r}`"))?,
                    None => 1,
                };
                let mut c = TableColumn::default();
                c.width = ColumnWidth::Ratio(ratio.max(1));
                c
            }
            _ => TableColumn::new(align(&spec[i..i + c.len_utf8()])?),
        };
        col.header = std::mem::take(&mut header);
        out.push(col);
    }
    Ok(out)
}
