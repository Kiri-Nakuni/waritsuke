//! 外部オブジェクトの命令（`\object`・`\blockobject`・`\overlay`）の `[…]` の読み取り。
//!
//! `[…]` は `キー=値` をコンマで区切った列。値にコンマを含めるときは `"…"` で囲む。`above`・`below` の値は
//! 名前を空白で区切った列。

use waritsuke_core::{
    Align, Anchor, BlockObject, Edge, InlineObject, Layer, Length, Object, ObjectWrap, Overlay, Placement, Plane,
    Region, Scaled, Side,
};

use crate::dimen::parse_length;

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
            ObjectCommand::Inline => &["alt", "name", "lines", "length", "wrap"],
            ObjectCommand::Block => &["alt", "name", "lines", "length", "align"],
            ObjectCommand::Overlay => &[
                "alt", "name", "anchor", "left", "right", "width", "top", "bottom", "height", "plane", "level",
                "above", "below", "repeat",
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
    lines: Option<u32>,
    length: Option<Length>,
    wrap: ObjectWrap,
    align: Align,
    anchor: Anchor,
    place: Placement,
    layer: Layer,
    repeat: bool,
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
                "alt" => o.object.alt = value.into(),
                "name" => o.object.name = Some(value.into()),
                "lines" => match value.parse::<u32>() {
                    Ok(n) if n >= 1 => o.lines = Some(n),
                    _ => return Err(format!("`lines` は 1 以上の整数：`{value}`")),
                },
                "length" => o.length = Some(parse_length(value)?),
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
                "anchor" => o.anchor = anchor(value)?,
                "left" => o.place.left = Some(edge(value)?),
                "right" => o.place.right = Some(edge(value)?),
                "top" => o.place.top = Some(edge(value)?),
                "bottom" => o.place.bottom = Some(edge(value)?),
                "width" => o.place.width = Some(parse_length(value)?),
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
        Ok(o)
    }

    /// インラインの外部オブジェクト。長さを省けば 1 字（`1zw`）。
    pub fn inline(self) -> InlineObject {
        InlineObject {
            object: self.object,
            length: self.length.unwrap_or(Length::Zw(Scaled::ONE)),
            lines: self.lines.unwrap_or(1),
            wrap: self.wrap,
        }
    }

    /// ブロックの外部オブジェクト。
    pub fn block(self) -> BlockObject {
        BlockObject { object: self.object, lines: self.lines.unwrap_or(1), length: self.length, align: self.align }
    }

    /// 重ねて描くもの。
    pub fn overlay(self) -> Overlay {
        Overlay { object: self.object, anchor: self.anchor, place: self.place, layer: self.layer, repeat: self.repeat }
    }
}

/// `anchor` の値：`paper`・`textblock`・`column<n>`・`folio<n>`（1 始まり）か、外部オブジェクトの名前。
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
        _ => {
            if let Some(n) = numbered("column") {
                Region::Column(n?)
            } else if let Some(n) = numbered("folio") {
                Region::Folio(n?)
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
    let Anchor::Region(region) = anchor(region)? else {
        return Err(format!("位置の基準は領域（`paper`・`textblock`・`column<n>`・`folio<n>`）：`{value}`"));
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
            if o.starts_with('-') { negate(l) } else { l }
        }
    };
    Ok(Edge { region, side, offset })
}

fn negate(l: Length) -> Length {
    match l {
        Length::Abs(s) => Length::Abs(waritsuke_core::Sp(-s.0)),
        Length::Zw(k) => Length::Zw(Scaled(-k.0)),
        Length::Zh(k) => Length::Zh(Scaled(-k.0)),
        Length::Em(k) => Length::Em(Scaled(-k.0)),
        Length::Ex(k) => Length::Ex(Scaled(-k.0)),
    }
}

/// コンマで区切る（`"…"` の中のコンマでは区切らない）。空の項目は除く。
fn split_items(s: &str) -> Vec<&str> {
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

fn unquote(v: &str) -> &str {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)
}
