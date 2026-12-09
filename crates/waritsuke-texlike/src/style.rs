//! 書体の指定（`\textstyle` の引数と略記）。
//!
//! 命令は、段落の既定の書体（本文なら主の書体、見出しなら階層の書体）からの差分（[`StyleDelta`]）を重ねて
//! いき、段落の終わりに既定の書体に当てて組版の書体（[`InlineStyle`]）にする。

use waritsuke_core::{FontShape, FontWeight, FontWidth, InlineStyle, Length, LineStyle, Scaled, Sp};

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
    pub fn parse(arg: &str, keys: StyleKeys) -> Result<StyleDelta, String> {
        let mut d = StyleDelta::default();
        for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some((key, value)) = item.split_once('=') else {
                return Err(format!("`キー=値` の形でない：`{item}`"));
            };
            if !d.read(key.trim(), value.trim(), keys)? {
                return Err(format!("知らないキー：`{}`", key.trim()));
            }
        }
        Ok(d)
    }

    /// 書体のキー一つを読む。書体のキーでなければ `false`。
    pub fn read(&mut self, key: &str, value: &str, keys: StyleKeys) -> Result<bool, String> {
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
            _ => return Ok(false),
        }
        Ok(true)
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
        })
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
        s
    }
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
