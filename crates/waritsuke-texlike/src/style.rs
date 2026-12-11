//! 書体の指定（`\textstyle` の引数と略記）。
//!
//! 命令は、段落の既定の書体（本文なら主の書体、見出しなら階層の書体）からの差分（[`StyleDelta`]）を重ねて
//! いき、段落の終わりに既定の書体に当てて組版の書体（[`InlineStyle`]）にする。

use waritsuke_core::{
    CodeStyle, Color, Fill, FontFeature, FontShape, FontWeight, FontWidth, InlineStyle, Length, LineStyle, Scaled, Sp,
    Stroke, TextRole,
};

use crate::color::ColorTable;

use crate::dimen::{parse_length, parse_scaled};

/// 書体の差分。`None` は重ねる先の値のまま。大きさは掛け、位置は足す。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct StyleDelta {
    family: Option<String>,
    weight: Option<FontWeight>,
    width: Option<FontWidth>,
    shape: Option<FontShape>,
    size: Option<Scaled>,
    raise: Option<Length>,
    /// 中で改行しない（`\mbox`）。内側に重ねても消えない。
    no_break: bool,
    /// 傍線・打ち消し線（`Some(None)` は引かない）。
    side_line: Option<Option<LineStyle>>,
    strike: Option<Option<LineStyle>>,
    /// 字の塗りの色と不透明度。
    color: Option<Color>,
    opacity: Option<Scaled>,
    /// 字の輪郭の線の色・太さ・不透明度（`stroke=none` は `Some(None)`）。
    stroke: Option<Option<Color>>,
    stroke_width: Option<Length>,
    stroke_opacity: Option<Scaled>,
    /// 背景のベタ塗り（`background=none` は `Some(None)`）。
    background: Option<Option<Color>>,
    /// OpenType の機能（外の指定の後に内の指定を足す）。
    features: Vec<FontFeature>,
    /// 欧字の役割（`\unit`・`\quantity`）。
    role: Option<TextRole>,
}

/// どのキーを読むか。見出しの引数では、大きさ（`size`）は見出しの字の大きさを表し、位置は動かせない。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleKeys {
    All,
    FaceOnly,
}

impl StyleDelta {
    /// `\textstyle` の引数：`キー=値` をコンマで区切った列。`family`（ファミリーの名前。`rm` は主のファミリー）、
    /// `weight`（`100`〜`900`、`regular`、`bold`）、`width`（`50`〜`200`。100 が普通の幅）、`shape`
    /// （`upright`・`italic`・`oblique`）、`size`（今の大きさに掛ける比）、`raise`（行と直角の方向に動かす量。
    /// 横組では上、縦組では右が正。今の量に足す）、`sideline`・`strike`（傍線・打ち消し線：`solid`・`wavy`・`none`）。
    ///
    /// 色のキー：`color`・`stroke`・`background`（色の式。[`crate::color`]。コンマを含む値は `"rgb:1,0,0"` のように
    /// 引用符で囲む。`stroke`・`background` は `none` で消す）、`opacity`・`strokeopacity`（0〜1）、`strokewidth`
    /// （長さ。既定は 0.03em）。
    ///
    /// `features`：OpenType の機能（[`parse_features`]）。
    pub fn parse(arg: &str, keys: StyleKeys, colors: &ColorTable) -> Result<StyleDelta, String> {
        let mut d = StyleDelta::default();
        for item in split_items(arg) {
            let Some((key, value)) = item.split_once('=') else {
                return Err(format!("`キー=値` の形でない：`{item}`"));
            };
            let value = value.trim();
            let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
            if !d.read(key.trim(), value, keys, colors)? {
                return Err(format!("知らないキー：`{}`", key.trim()));
            }
        }
        Ok(d)
    }

    /// 書体のキー一つを読む。書体のキーでなければ `false`。
    pub fn read(&mut self, key: &str, value: &str, keys: StyleKeys, colors: &ColorTable) -> Result<bool, String> {
        let opacity = || {
            value
                .parse::<f64>()
                .ok()
                .filter(|v| (0.0..=1.0).contains(v))
                .map(|v| Scaled((v * 65536.0).round() as i32))
                .ok_or_else(|| format!("`{key}` は 0〜1：`{value}`"))
        };
        let maybe_color = || if value == "none" { Ok(None) } else { colors.parse(value).map(Some) };
        let number = |lo: u16, hi: u16| {
            value
                .parse::<u16>()
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or_else(|| format!("`{key}` の値：`{value}`"))
        };
        match key {
            "family" => self.family = Some(if value == "rm" { String::new() } else { value.to_owned() }),
            "weight" => {
                self.weight = Some(match value {
                    "regular" => FontWeight::REGULAR,
                    "bold" => FontWeight::BOLD,
                    _ => FontWeight(number(100, 900)?),
                })
            }
            "width" => self.width = Some(FontWidth(number(50, 200)?)),
            "shape" => {
                self.shape = Some(match value {
                    "upright" => FontShape::Upright,
                    "italic" => FontShape::Italic,
                    "oblique" => FontShape::Oblique,
                    _ => return Err(format!("`shape` は `upright`・`italic`・`oblique`：`{value}`")),
                })
            }
            "size" if keys == StyleKeys::All => self.size = Some(parse_scaled(value)?),
            "raise" if keys == StyleKeys::All => self.raise = Some(parse_length(value)?),
            "sideline" | "strike" if keys == StyleKeys::All => {
                let line = match value {
                    "solid" => Some(LineStyle::Solid),
                    "wavy" => Some(LineStyle::Wavy),
                    "none" => None,
                    _ => return Err(format!("`{key}` は `solid`・`wavy`・`none`：`{value}`")),
                };
                if key == "sideline" {
                    self.side_line = Some(line);
                } else {
                    self.strike = Some(line);
                }
            }
            "color" if keys == StyleKeys::All => self.color = Some(colors.parse(value)?),
            "opacity" if keys == StyleKeys::All => self.opacity = Some(opacity()?),
            "stroke" if keys == StyleKeys::All => self.stroke = Some(maybe_color()?),
            "strokewidth" if keys == StyleKeys::All => self.stroke_width = Some(parse_length(value)?),
            "strokeopacity" if keys == StyleKeys::All => self.stroke_opacity = Some(opacity()?),
            "background" if keys == StyleKeys::All => self.background = Some(maybe_color()?),
            "features" if keys == StyleKeys::All => self.features.extend(parse_features(value)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 字の塗りの色だけの差分（`\textcolor`）。
    pub fn color(color: Color) -> StyleDelta {
        StyleDelta { color: Some(color), ..StyleDelta::default() }
    }

    /// 背景のベタ塗りだけの差分（`\colorbox`）。
    pub fn background(color: Color) -> StyleDelta {
        StyleDelta { background: Some(Some(color)), ..StyleDelta::default() }
    }

    /// 略記の命令（`\textbf` など）の差分。略記でなければ `None`。`\textsf`・`\texttt`・`\textgt` はファミリー
    /// `sans`・`mono`・`gothic`、`\textrm`・`\textmc` は主のファミリー。`\uline`・`\uwave` は傍線（直線・波線）、
    /// `\sout` は打ち消し線（ulem パッケージの名前）。
    pub fn shorthand(name: &str) -> Option<StyleDelta> {
        let mut d = StyleDelta::default();
        match name {
            "textbf" => d.weight = Some(FontWeight::BOLD),
            "textmd" => d.weight = Some(FontWeight::REGULAR),
            "textit" => d.shape = Some(FontShape::Italic),
            "textsl" => d.shape = Some(FontShape::Oblique),
            "textup" => d.shape = Some(FontShape::Upright),
            "textrm" | "textmc" => d.family = Some(String::new()),
            "textgt" => d.family = Some("gothic".into()),
            "textsf" => d.family = Some("sans".into()),
            "texttt" => d.family = Some("mono".into()),
            "uline" => d.side_line = Some(Some(LineStyle::Solid)),
            "uwave" => d.side_line = Some(Some(LineStyle::Wavy)),
            "sout" => d.strike = Some(Some(LineStyle::Solid)),
            _ => return None,
        }
        Some(d)
    }

    /// `self` の内側に `inner` を重ねた差分。
    pub fn then(&self, inner: &StyleDelta) -> Result<StyleDelta, String> {
        Ok(StyleDelta {
            family: inner.family.clone().or_else(|| self.family.clone()),
            weight: inner.weight.or(self.weight),
            width: inner.width.or(self.width),
            shape: inner.shape.or(self.shape),
            size: match (self.size, inner.size) {
                (Some(a), Some(b)) => Some(mul(a, b)),
                (a, b) => b.or(a),
            },
            raise: match (self.raise, inner.raise) {
                (Some(a), Some(b)) => Some(add(a, b)?),
                (a, b) => b.or(a),
            },
            no_break: self.no_break || inner.no_break,
            side_line: inner.side_line.or(self.side_line),
            strike: inner.strike.or(self.strike),
            color: inner.color.clone().or_else(|| self.color.clone()),
            opacity: inner.opacity.or(self.opacity),
            stroke: inner.stroke.clone().or_else(|| self.stroke.clone()),
            stroke_width: inner.stroke_width.or(self.stroke_width),
            stroke_opacity: inner.stroke_opacity.or(self.stroke_opacity),
            background: inner.background.clone().or_else(|| self.background.clone()),
            features: self.features.iter().chain(&inner.features).copied().collect(),
            role: inner.role.or(self.role),
        })
    }

    /// 欧字の役割の差分（`\unit`・`\quantity`）。
    pub fn role(role: TextRole) -> StyleDelta {
        StyleDelta { role: Some(role), ..StyleDelta::default() }
    }

    /// 中で改行しない差分（`\mbox`）。
    pub fn no_break() -> StyleDelta {
        StyleDelta { no_break: true, ..StyleDelta::default() }
    }

    /// 既定の書体 `base` に当てる。
    pub fn apply(&self, base: &InlineStyle) -> InlineStyle {
        let mut s = base.clone();
        if let Some(family) = &self.family {
            s.family = family.clone();
        }
        s.weight = self.weight.unwrap_or(base.weight);
        s.width = self.width.unwrap_or(base.width);
        s.shape = self.shape.unwrap_or(base.shape);
        s.size = self.size.map_or(base.size, |k| mul(base.size, k));
        // 段落の既定の書体は位置を動かさない（見出しの書体に `raise` はない）。
        s.raise = self.raise.unwrap_or(base.raise);
        s.no_break = self.no_break || base.no_break;
        s.side_line = self.side_line.unwrap_or(base.side_line);
        s.strike = self.strike.unwrap_or(base.strike);
        if self.color.is_some() || self.opacity.is_some() {
            let color = self.color.clone().or_else(|| base.fill.as_ref().map(|f| f.color.clone()));
            let mut fill = Fill::new(color.unwrap_or(Color::BLACK));
            fill.alpha = self.opacity.or(base.fill.as_ref().map(|f| f.alpha)).unwrap_or(Scaled::ONE);
            s.fill = Some(fill);
        }
        match &self.stroke {
            Some(None) => s.stroke = None,
            Some(Some(c)) => {
                let mut st = Stroke::new(c.clone(), self.stroke_width.unwrap_or(DEFAULT_STROKE_WIDTH));
                st.alpha = self.stroke_opacity.unwrap_or(Scaled::ONE);
                s.stroke = Some(st);
            }
            None => {
                if let Some(st) = &mut s.stroke {
                    st.width = self.stroke_width.unwrap_or(st.width);
                    st.alpha = self.stroke_opacity.unwrap_or(st.alpha);
                }
            }
        }
        if let Some(b) = &self.background {
            s.background = b.clone().map(Fill::new);
        }
        s.features.extend(self.features.iter().copied());
        s.role = self.role.unwrap_or(base.role);
        s
    }

    /// コード（`\code`）の差分：ファミリー `family`（空なら変えない）と、合字・文脈に応じた代替字形を切る機能。
    pub fn code(family: &str) -> StyleDelta {
        StyleDelta {
            family: (!family.is_empty()).then(|| family.to_owned()),
            features: CodeStyle::default().features,
            ..StyleDelta::default()
        }
    }
}

/// OpenType の機能の列を読む：空白で区切った `+liga`（入れる）、`-calt`（切る）、`salt=2`（番号）。タグは
/// 4 字までの ASCII（短ければ空白で埋める）。
pub(crate) fn parse_features(value: &str) -> Result<Vec<FontFeature>, String> {
    value
        .split_whitespace()
        .map(|item| {
            let (name, v) = if let Some(n) = item.strip_prefix('+') {
                (n, 1)
            } else if let Some(n) = item.strip_prefix('-') {
                (n, 0)
            } else if let Some((n, v)) = item.split_once('=') {
                (n, v.parse::<u32>().map_err(|_| format!("機能の値は 0 以上の整数：`{item}`"))?)
            } else {
                return Err(format!("機能は `+tag`・`-tag`・`tag=数`：`{item}`"));
            };
            if name.is_empty() || name.len() > 4 || !name.is_ascii() {
                return Err(format!("機能のタグは 4 字までの ASCII：`{item}`"));
            }
            let mut tag = [b' '; 4];
            tag[..name.len()].copy_from_slice(name.as_bytes());
            Ok(FontFeature { tag, value: v })
        })
        .collect()
}

/// 輪郭の線の太さの既定（contour パッケージの `\\contourlength` の既定）。
const DEFAULT_STROKE_WIDTH: Length = Length::Em(Scaled(65536 * 3 / 100));

/// `キー=値` の列をコンマで分ける（引用符の中のコンマでは分けない）。
fn split_items(arg: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (k, c) in arg.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(&arg[start..k]);
                start = k + 1;
            }
            _ => {}
        }
    }
    out.push(&arg[start..]);
    out.into_iter().map(str::trim).filter(|s| !s.is_empty()).collect()
}

fn mul(a: Scaled, b: Scaled) -> Scaled {
    Scaled(((i64::from(a.0) * i64::from(b.0)) >> 16) as i32)
}

fn add(a: Length, b: Length) -> Result<Length, String> {
    match (a, b) {
        (Length::Abs(x), Length::Abs(y)) => Ok(Length::Abs(x + y)),
        (Length::Zw(x), Length::Zw(y)) => Ok(Length::Zw(Scaled(x.0 + y.0))),
        (Length::Abs(x), other) | (other, Length::Abs(x)) if x == Sp::ZERO => Ok(other),
        _ => Err("`raise` を単位の違う量に重ねられない".into()),
    }
}
