//! 見出し（`\heading` の引数と、フロントマターの階層ごとの既定 `heading1`〜`heading9`）。
//!
//! 見出しの指定は、組み込みの既定（[`builtin`]）、フロントマターのその階層の指定、`\heading` の引数の順に
//! 重ねる。引数はどれも `キー=値` をコンマで区切った列で、同じキーを使う。

use waritsuke_core::{Direction, HeadingSpan, InlineStyle, Length, ParagraphStyle, Scaled};

use crate::body::paragraph_style;
use crate::dimen::parse_scaled;
use crate::style::{StyleDelta, StyleKeys};

/// 見出し一つの指定（重ねた結果）。
#[derive(Clone, Debug)]
pub(crate) struct HeadingSpec {
    pub size: Scaled,
    pub lines: u32,
    pub span: HeadingSpan,
    pub style: ParagraphStyle,
    /// 見出しの文字列の既定の書体（本文の書体からの差分）。
    pub face: StyleDelta,
}

impl HeadingSpec {
    /// 見出しの文字列の既定の書体。
    pub fn inline_style(&self) -> InlineStyle {
        self.face.apply(&InlineStyle::default())
    }

    /// `arg` を重ねる。`level` のキーは `\heading` だけが持ち、ここでは読まない（[`level_of`]）。
    pub fn apply(&mut self, arg: &str) -> Result<(), String> {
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
                "level" => {}
                "lines" => self.lines = count("行取りの行数")?,
                "size" => {
                    let s = parse_scaled(value)?;
                    if s.0 <= 0 {
                        return Err(format!("見出しの字の大きさは正の数：`{value}`"));
                    }
                    self.size = s;
                }
                "span" => {
                    self.span = match value {
                        "all" => HeadingSpan::All,
                        "column" => HeadingSpan::Column,
                        _ => return Err(format!("`span` は `all`・`column` のどちらか：`{value}`")),
                    }
                }
                "align" | "start" | "end" | "first" => self.style = paragraph_style(item, self.style)?,
                _ => {
                    let mut d = StyleDelta::default();
                    if !d.read(key, value, StyleKeys::FaceOnly)? {
                        return Err(format!("見出しの知らないキー：`{key}`"));
                    }
                    self.face = self.face.then(&d)?;
                }
            }
        }
        Ok(())
    }
}

/// `\heading` の引数の階層（`level`。既定 1）。
pub(crate) fn level_of(arg: &str) -> Result<u8, String> {
    for item in arg.split(',').map(str::trim) {
        if let Some((key, value)) = item.split_once('=')
            && key.trim() == "level"
        {
            return match value.trim().parse::<u32>() {
                Ok(n) if n >= 1 => Ok(n.min(u32::from(u8::MAX)) as u8),
                _ => Err(format!("見出しの階層は 1 以上の整数：`{}`", value.trim())),
            };
        }
    }
    Ok(1)
}

/// 見出しの階層ごとの既定（組み込みの既定に、フロントマターの `headingN` を重ねたもの）。
#[derive(Clone, Debug)]
pub(crate) struct HeadingLevels {
    direction: Direction,
    /// 階層 1〜9 のフロントマターの指定（確かめてある）。
    custom: [Option<String>; 9],
}

impl Default for HeadingLevels {
    fn default() -> HeadingLevels {
        HeadingLevels::new(Direction::Tate)
    }
}

impl HeadingLevels {
    pub fn new(direction: Direction) -> HeadingLevels {
        HeadingLevels { direction, custom: Default::default() }
    }

    /// フロントマターの `heading{level}` を足す。誤りがあれば足さない。
    pub fn set(&mut self, level: u8, arg: &str) -> Result<(), String> {
        let mut probe = builtin(level, self.direction);
        probe.apply(arg)?;
        if arg.split(',').any(|i| i.split_once('=').is_some_and(|(k, _)| k.trim() == "level")) {
            return Err("`level` は `\\heading` だけに書ける".into());
        }
        self.custom[usize::from(level) - 1] = Some(arg.to_owned());
        Ok(())
    }

    /// 階層 `level` の既定。階層 4 以上で指定がなければ、指定のある最も近い上の階層（なければ組み込みの既定）。
    pub fn spec(&self, level: u8) -> HeadingSpec {
        let mut spec = builtin(level, self.direction);
        let own = (1..=level.min(9)).rev().find_map(|l| {
            let arg = self.custom[usize::from(l) - 1].as_deref()?;
            (l == level || l >= 3).then_some(arg)
        });
        if let Some(arg) = own {
            spec.apply(arg).expect("フロントマターで確かめてある");
        }
        spec
    }
}

/// 組み込みの既定。JLReq §4.1.3 の例（本文 9 ポイントに対して大見出し 14、中見出し 12、小見出し 10 ポイント。
/// 縦組は行頭そろえで、本文の字の大きさの 4・6・8 字下げ。横組の大・中見出しは中央そろえ）による。行取りは
/// 5・3・2 行。書体は本文と同じ。4 以上の階層は小見出しと同じ。
fn builtin(level: u8, direction: Direction) -> HeadingSpec {
    let k = usize::from(level.clamp(1, 3) - 1);
    let align = match direction {
        Direction::Yoko if k < 2 => waritsuke_core::Align::Center,
        _ => waritsuke_core::Align::Start,
    };
    let start_indent = match direction {
        Direction::Tate => Length::Zw(Scaled(65536 * [4, 6, 8][k])),
        _ => Length::default(),
    };
    HeadingSpec {
        size: Scaled(65536 * [14, 12, 10][k] / 9),
        lines: [5, 3, 2][k],
        span: HeadingSpan::Column,
        style: ParagraphStyle { align, start_indent, ..ParagraphStyle::default() },
        face: StyleDelta::default(),
    }
}
