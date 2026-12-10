//! 外部オブジェクトの命令（`\object`・`\blockobject`・`\overlay`）と振分け（`\furiwake`）の `[…]` の読み取り。
//!
//! `[…]` は `キー=値` をコンマで区切った列。値にコンマを含めるときは `"…"` で囲む。`above`・`below` の値は
//! 名前を空白で区切った列。

use waritsuke_core::{
    Align, Anchor, BlockLines, BlockObject, Bracket, BracketKind, Edge, Float, FloatArea, FloatOffset, Furiwake,
    InlineObject, Layer, Length, NoteKind, Object, ObjectWrap, Overlay, Placement, Plane, Region, Scaled, Side,
    WrapSide,
};

use crate::dimen::{parse_length, parse_scaled};

/// 外部オブジェクトの命令の種類。読めるキーが違う。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ObjectCommand {
    Inline,
    Block,
    Overlay,
}

impl ObjectCommand {
    /// この命令の読むキー（`alt`・`name` は共通）。
    fn keys(self) -> &'static [&'static str] {
        match self {
            ObjectCommand::Inline => &["alt", "name", "media", "lines", "length", "wrap", "descent"],
            ObjectCommand::Block => &[
                "alt",
                "name",
                "media",
                "lines",
                "height",
                "length",
                "align",
                "float",
                "window",
                "wrap",
                "headoffset",
                "sideoffset",
                "caption",
                "captionside",
                "captiongap",
            ],
            ObjectCommand::Overlay => &[
                "alt", "name", "media", "anchor", "left", "right", "width", "top", "bottom", "height", "plane",
                "level", "above", "below", "repeat",
            ],
        }
    }

    fn command(self) -> &'static str {
        match self {
            ObjectCommand::Inline => "\\object",
            ObjectCommand::Block => "\\blockobject",
            ObjectCommand::Overlay => "\\overlay",
        }
    }
}

/// 読んだ `[…]`。命令ごとの値に組み立てる。
#[derive(Default)]
pub(crate) struct ObjectOptions {
    object: Object,
    pub caption_range: Option<std::ops::Range<usize>>,
    pub caption_side: waritsuke_core::CaptionSide,
    pub caption_gap: Length,
    lines: Option<u32>,
    /// ブロックの行送り方向の長さ（行取りに切り上げる）。
    height: Option<Length>,
    length: Option<Length>,
    wrap: ObjectWrap,
    align: Align,
    anchor: Anchor,
    place: Placement,
    layer: Layer,
    repeat: bool,
    float: Option<Float>,
    window: Option<u8>,
    side: Option<WrapSide>,
    /// 天地の浮動体の版面の辺からのずれ。
    offset: Option<FloatOffset>,
    /// インラインの外部オブジェクトの深さ。
    descent: Option<Length>,
}

impl ObjectOptions {
    /// `{key}` と `[…]`（なければ `None`）を読む。
    pub fn parse(command: ObjectCommand, key: &str, options: Option<&str>) -> Result<Self, String> {
        let key = key.trim();
        if key.is_empty() {
            return Err(format!("`{}` の引数（ファイルのパス）が空", command.command()));
        }
        let mut o = ObjectOptions {
            object: Object { key: key.into(), ..Object::default() },
            align: Align::Center,
            ..ObjectOptions::default()
        };
        let mut seen = Vec::new();
        for item in split_items(options.unwrap_or("")) {
            let Some((k, value)) = item.split_once('=') else {
                return Err(format!("`キー=値` の形でない：`{item}`"));
            };
            let (k, value) = (k.trim(), unquote(value.trim()));
            if !command.keys().contains(&k) {
                return Err(format!("`{}` に `{k}` は指定できない", command.command()));
            }
            if seen.contains(&k) {
                return Err(format!("`{k}` が二度指定された"));
            }
            seen.push(k);
            let names = || value.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            match k {
                "caption" => {
                    let start = value.as_ptr() as usize - options.unwrap_or("").as_ptr() as usize;
                    o.caption_range = Some(start..start + value.len());
                }
                "captiongap" => o.caption_gap = parse_length(value)?,
                "captionside" => {
                    o.caption_side = match value {
                        "before" => waritsuke_core::CaptionSide::Before,
                        "after" => waritsuke_core::CaptionSide::After,
                        _ => return Err(format!("キャプションの側は before・after のどちらか：`{value}`")),
                    }
                }
                "alt" => o.object.alt = value.into(),
                "media" => o.object.media = Some(value.into()),
                "descent" => o.descent = Some(parse_length(value)?),
                "name" => o.object.name = Some(value.into()),
                "lines" => match value.parse::<u32>() {
                    Ok(n) if n >= 1 => o.lines = Some(n),
                    _ => return Err(format!("`lines` は 1 以上の整数：`{value}`")),
                },
                "length" => o.length = Some(parse_length(value)?),
                "wrap" if command == ObjectCommand::Block => {
                    o.side = Some(match value {
                        "left" => WrapSide::Left,
                        "right" => WrapSide::Right,
                        "foreedge" => WrapSide::ForeEdge,
                        "gutter" => WrapSide::Gutter,
                        _ => {
                            return Err(format!("`wrap` は `left`・`right`・`foreedge`・`gutter` のどれか：`{value}`"));
                        }
                    })
                }
                "wrap" => {
                    o.wrap = match value {
                        "expand" => ObjectWrap::Expand,
                        "around" => ObjectWrap::RunAround,
                        _ => return Err(format!("`wrap` は `expand`・`around` のどれか：`{value}`")),
                    }
                }
                "align" => {
                    o.align = match value {
                        "start" => Align::Start,
                        "center" => Align::Center,
                        "end" => Align::End,
                        _ => return Err(format!("`align` は `start`・`center`・`end` のどれか：`{value}`")),
                    }
                }
                "headoffset" => o.offset.get_or_insert_default().head = parse_length(value)?,
                "sideoffset" => o.offset.get_or_insert_default().side = parse_length(value)?,
                "float" => {
                    let area = match value {
                        "page" => FloatArea::Page,
                        "spread" => FloatArea::Spread,
                        "top" => FloatArea::Top,
                        "bottom" => FloatArea::Bottom,
                        "topbottom" => FloatArea::TopOrBottom,
                        "here" => FloatArea::Here,
                        _ => {
                            return Err(format!(
                                "`float` は `page`・`spread`・`top`・`bottom`・`topbottom`・`here` のどれか：`{value}`"
                            ));
                        }
                    };
                    o.float = Some(Float { area, ..Float::default() });
                }
                "window" => match value.parse::<u8>() {
                    Ok(w) => o.window = Some(w),
                    _ => return Err(format!("`window` は 0 以上の整数：`{value}`")),
                },
                "anchor" => o.anchor = anchor(value)?,
                "left" => o.place.left = Some(edge(value)?),
                "right" => o.place.right = Some(edge(value)?),
                "top" => o.place.top = Some(edge(value)?),
                "bottom" => o.place.bottom = Some(edge(value)?),
                "width" => o.place.width = Some(parse_length(value)?),
                "height" if command == ObjectCommand::Block => o.height = Some(parse_length(value)?),
                "height" => o.place.height = Some(parse_length(value)?),
                "plane" => {
                    o.layer.plane = match value {
                        "over" => Plane::Over,
                        "under" => Plane::Under,
                        _ => return Err(format!("`plane` は `over`・`under` のどれか：`{value}`")),
                    }
                }
                "level" => o.layer.level = value.parse().map_err(|_| format!("`level` は整数：`{value}`"))?,
                "above" => o.layer.above = names(),
                "below" => o.layer.below = names(),
                "repeat" => {
                    o.repeat = match value {
                        "true" => true,
                        "false" => false,
                        _ => return Err(format!("`repeat` は `true`・`false` のどれか：`{value}`")),
                    }
                }
                _ => unreachable!("命令の読むキー"),
            }
        }
        for (keys, what) in [(["left", "right", "width"], "横"), (["top", "bottom", "height"], "縦")] {
            if keys.iter().all(|k| seen.contains(k)) {
                return Err(format!("{what}の位置は `{}`・`{}`・`{}` のうち二つまで", keys[0], keys[1], keys[2]));
            }
        }
        match (&mut o.float, o.window) {
            (Some(f), Some(w)) => f.window = w,
            (None, Some(_)) => return Err("`window` は `float` と一緒に書く".into()),
            _ => {}
        }
        match (&mut o.float, o.side) {
            (Some(f), Some(side)) if !matches!(f.area, FloatArea::Page | FloatArea::Spread) => f.wrap = Some(side),
            (_, Some(_)) => return Err("`wrap` は天地の `float`（`top`・`bottom`・`topbottom`）と一緒に書く".into()),
            _ => {}
        }
        match (&mut o.float, o.offset) {
            (Some(f), Some(off)) if !matches!(f.area, FloatArea::Page | FloatArea::Spread) => f.offset = off,
            (_, Some(_)) => {
                return Err(
                    "`headoffset`・`sideoffset` は天地の `float`（`top`・`bottom`・`topbottom`）と一緒に書く".into()
                );
            }
            _ => {}
        }
        if o.lines.is_some() && o.height.is_some() {
            return Err("`lines` と `height` は一緒に書けない".into());
        }
        if o.descent.is_some() && o.wrap == ObjectWrap::RunAround {
            return Err("`descent` は `wrap=around` と一緒に書けない".into());
        }
        Ok(o)
    }

    /// インラインの外部オブジェクト。長さを省けば 1 字（`1zw`）。
    pub fn inline(self) -> InlineObject {
        InlineObject {
            object: self.object,
            length: self.length.unwrap_or(Length::Zw(Scaled::ONE)),
            lines: self.lines.unwrap_or(1),
            wrap: self.wrap,
            descent: self.descent,
        }
    }

    /// ブロックの外部オブジェクト。
    pub fn block(self, caption: Option<waritsuke_core::Caption>) -> BlockObject {
        BlockObject {
            caption,
            object: self.object,
            lines: self.height.map_or(BlockLines::Lines(self.lines.unwrap_or(1)), BlockLines::Length),
            length: self.length,
            align: self.align,
            float: self.float,
        }
    }

    /// 重ねて描くもの。
    pub fn overlay(self) -> Overlay {
        Overlay { object: self.object, anchor: self.anchor, place: self.place, layer: self.layer, repeat: self.repeat }
    }
}

/// `anchor` の値：`paper`・`textblock`・`column<n>`・`folio<n>`・`notes<n>`（1 始まり）・`headnotes`・`sidenotes`・
/// `footnotes`（並列注の領域）か、外部オブジェクトの名前（その名前のオブジェクトがなければ、飾りが公開した領域）。
fn anchor(value: &str) -> Result<Anchor, String> {
    let numbered = |prefix: &str| -> Option<Result<u32, String>> {
        let n = value.strip_prefix(prefix)?;
        Some(match n.parse::<u32>() {
            Ok(n) if n >= 1 => Ok(n - 1),
            _ => Err(format!("`{prefix}` の後ろは 1 以上の整数：`{value}`")),
        })
    };
    Ok(Anchor::Region(match value {
        "" => return Err("`anchor` が空".into()),
        "paper" => Region::Paper,
        "textblock" => Region::TextBlock,
        "headnotes" => Region::Parallel(NoteKind::Headnote),
        "sidenotes" => Region::Parallel(NoteKind::Sidenote),
        "footnotes" => Region::Parallel(NoteKind::Footnote),
        _ => {
            if let Some(n) = numbered("column") {
                Region::Column(n?)
            } else if let Some(n) = numbered("folio") {
                Region::Folio(n?)
            } else if let Some(n) = numbered("notes") {
                Region::Notes(n?)
            } else {
                return Ok(Anchor::Object(value.into()));
            }
        }
    }))
}

/// 領域の辺：`<領域>.<left|right|top|bottom|center>`、後ろに `+長さ`・`-長さ` を付けられる（`textblock.right+3mm`）。
fn edge(value: &str) -> Result<Edge, String> {
    let bad =
        || format!("位置は `領域.辺` か `領域.辺±長さ`（辺は `left`・`right`・`top`・`bottom`・`center`）：`{value}`");
    let (region, rest) = value.split_once('.').ok_or_else(bad)?;
    // 領域の名前でなければ、飾りが公開した領域（オブジェクトの辺は指せない）。
    let region = match anchor(region)? {
        Anchor::Region(r) => r,
        Anchor::Object(name) => Region::Named(name),
        _ => return Err(format!("位置の基準は領域：`{value}`")),
    };
    let cut = rest.find(['+', '-']).unwrap_or(rest.len());
    let side = match &rest[..cut] {
        "left" => Side::Left,
        "right" => Side::Right,
        "top" => Side::Top,
        "bottom" => Side::Bottom,
        "center" => Side::Center,
        _ => return Err(bad()),
    };
    let offset = match &rest[cut..] {
        "" => Length::default(),
        o => {
            let l = parse_length(&o[1..])?;
            if o.starts_with('-') { -l } else { l }
        }
    };
    Ok(Edge { region, side, offset })
}

/// `\furiwake` の `[…]`（なければ `None`）を読む。項目は空。
///
/// キー：`fontsize`（字の大きさ。`zw` は本文の字の大きさに対する比）、`lines`（行取りの行数）、`measure`（行の長さ）、`gap`（項目の
/// 間）、`linegap`（項目の中の行の間）、`open`・`close`（括弧の字）、`openimage`・`closeimage`（括弧の画像の
/// パス。字より優先）、`bracketwidth`（括弧の幅。本文の字の大きさに対する比。既定 1）。括弧は `open`・`close`・
/// `openimage`・`closeimage` のどれかを書けば両側に付く（書かない側は `｛`・`｝`。`open=`・`close=` と値を空に
/// した側には付けない）。値の `]`・`{` などは `"…"` で囲んで書く（`open="{"`）。
pub(crate) fn furiwake(options: Option<&str>) -> Result<Furiwake, String> {
    let mut f = Furiwake::default();
    // 側ごとに、書かれていない（`None`）・付けない（`Some(None)`）・付ける。
    let (mut open, mut close): (Option<Option<BracketKind>>, Option<Option<BracketKind>>) = (None, None);
    let mut width = Scaled::ONE;
    let mut seen = Vec::new();
    for item in split_items(options.unwrap_or("")) {
        let Some((k, value)) = item.split_once('=') else {
            return Err(format!("`キー=値` の形でない：`{item}`"));
        };
        let (k, value) = (k.trim(), unquote(value.trim()));
        if seen.contains(&k) {
            return Err(format!("`{k}` が二度指定された"));
        }
        seen.push(k);
        let positive = |what: &str| -> Result<Scaled, String> {
            let s = parse_scaled(value)?;
            if s.0 <= 0 {
                return Err(format!("{what}は正の数：`{value}`"));
            }
            Ok(s)
        };
        let one_char = || -> Result<Option<BracketKind>, String> {
            let mut cs = value.chars();
            match (cs.next(), cs.next()) {
                (None, _) => Ok(None),
                (Some(c), None) => Ok(Some(BracketKind::Char(c))),
                _ => Err(format!("括弧は一字（空ならその側に付けない）：`{value}`")),
            }
        };
        let image = || -> Result<BracketKind, String> {
            if value.is_empty() {
                return Err("括弧の画像のパスが空".into());
            }
            Ok(BracketKind::Object(Object { key: value.into(), ..Object::default() }))
        };
        match k {
            "fontsize" => {
                if value.starts_with('-') {
                    return Err(format!("振分けの字の大きさは正の長さ：`{value}`"));
                }
                f.size = parse_length(value)?;
            }
            "lines" => {
                let n: u32 = value.parse().map_err(|_| format!("行数は 1 以上の整数：`{value}`"))?;
                if n == 0 {
                    return Err(format!("行数は 1 以上の整数：`{value}`"));
                }
                f.lines = Some(n);
            }
            "measure" => f.measure = Some(parse_length(value)?),
            "gap" => f.item_gap = parse_length(value)?,
            "linegap" => f.line_gap = parse_length(value)?,
            "bracketwidth" => width = positive("括弧の幅")?,
            "open" if open.is_none() => open = Some(one_char()?),
            "close" if close.is_none() => close = Some(one_char()?),
            "openimage" => open = Some(Some(image()?)),
            "closeimage" => close = Some(Some(image()?)),
            "open" | "close" => {}
            _ => return Err(format!("`\\furiwake` に `{k}` は指定できない")),
        }
    }
    if open.is_some() || close.is_some() {
        let bracket = |k: Option<Option<BracketKind>>, c: char| {
            k.unwrap_or(Some(BracketKind::Char(c))).map(|kind| Bracket { kind, width })
        };
        f.brackets = [bracket(open, '｛'), bracket(close, '｝')];
    }
    Ok(f)
}

/// コンマで区切る（`"…"` の中のコンマでは区切らない）。空の項目は除く。
pub(crate) fn split_items(s: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let (mut from, mut quoted) = (0, false);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                items.push(s[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    items.push(s[from..].trim());
    items.retain(|s| !s.is_empty());
    items
}

pub(crate) fn unquote(v: &str) -> &str {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)
}
