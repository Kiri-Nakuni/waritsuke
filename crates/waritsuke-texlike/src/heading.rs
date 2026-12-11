//! 見出し（`\heading` の引数と、フロントマターの階層ごとの既定 `heading1`〜`heading9`）。
//!
//! 見出しの指定は、組み込みの既定（[`builtin`]）、フロントマターのその階層の指定、`\heading` の引数の順に
//! 重ねる。引数はどれも `キー=値` をコンマで区切った列で、同じキーを使う。

use waritsuke_core::{
    Direction, HeadingForm, HeadingPunctuation, HeadingSpan, InlineStyle, Length, ParagraphStyle, Scaled,
};

use crate::body::paragraph_style;
use crate::dimen::{parse_length, parse_scaled};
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
    /// 副題の字の大きさ（本文に対する比）。`None` は見出しの 2/3（JLReq §4.1.6）。
    pub subsize: Option<Scaled>,
    /// 行頭そろえの見出しで、副題を見出しより下げる量（本文の字の大きさで解決する）。
    pub subindent: Length,
    /// 副題の書体（見出しの書体からの差分。`subfamily` などのキー）。
    pub subface: StyleDelta,
    /// 主見出しの終わりから副題までの距離。`None` は主見出しの字の大きさの二分。
    pub subgap: Option<Length>,
    /// 行取りの始めから見出しまでの距離。`None` は中央。
    pub offset: Option<Length>,
    /// 別行見出しか同行見出しか。
    pub form: HeadingForm,
    /// 見出しの中の約物の空き。
    pub punct: HeadingPunctuation,
    /// すぐ前が見出しのときの行取り。
    pub afterlines: Option<u32>,
    pub textlines: Option<u32>,
    /// 目次に載せるか（`toc`）。
    pub contents: bool,
}

impl HeadingSpec {
    /// 見出しの文字列の既定の書体。
    pub fn inline_style(&self) -> InlineStyle {
        self.face.apply(&InlineStyle::default())
    }

    /// 副題の文字列の既定の書体：見出しの書体に `subface` を重ねたもの。
    pub fn subtitle_inline_style(&self) -> Result<InlineStyle, String> {
        Ok(self.face.then(&self.subface)?.apply(&InlineStyle::default()))
    }

    /// 副題の字の大きさ。
    pub fn subtitle_size(&self) -> Scaled {
        self.subsize.unwrap_or(Scaled(self.size.0 * 2 / 3))
    }

    /// 副題の段落の整形：見出しのそろえと字下げを受け継ぎ、行頭そろえなら `subindent` だけ下げる（JLReq §4.1.6）。
    /// `\para` の指定はない（副題の中の `\para` は副題の段落の整形 `own` になり、そちらが勝つ）。
    pub fn subtitle_style(&self, own: ParagraphStyle) -> ParagraphStyle {
        if own != ParagraphStyle::default() {
            return own;
        }
        let mut style = self.style;
        if style.align == waritsuke_core::Align::Start {
            style.start_indent = try_add(style.start_indent, self.subindent).unwrap_or(style.start_indent);
        }
        style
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
                "subsize" => {
                    let s = parse_scaled(value)?;
                    if s.0 <= 0 {
                        return Err(format!("副題の字の大きさは正の数：`{value}`"));
                    }
                    self.subsize = Some(s);
                }
                "subindent" => self.subindent = parse_length(value)?,
                "subgap" => self.subgap = Some(parse_length(value)?),
                "offset" => self.offset = Some(parse_length(value)?),
                "punct" => {
                    self.punct = match value {
                        "half" => HeadingPunctuation::Normal,
                        "quarter" => HeadingPunctuation::Quarter,
                        "solid" => HeadingPunctuation::Solid,
                        _ => return Err(format!("`punct` は `half`・`quarter`・`solid` のどれか：`{value}`")),
                    }
                }
                "afterlines" => self.afterlines = Some(count("続けて掲げるときの行取りの行数")?),
                "textlines" => self.textlines = Some(count("窓見出しの見出しの行数")?),
                "toc" => {
                    self.contents = match value {
                        "true" => true,
                        "false" => false,
                        _ => return Err(format!("`toc` は `true`・`false` のどちらか：`{value}`")),
                    }
                }
                "form" => {
                    self.form = match value {
                        "block" => HeadingForm::Block,
                        "runin" => HeadingForm::RunIn,
                        "cutin" => HeadingForm::CutIn,
                        _ => return Err(format!("`form` は `block`・`runin` のどちらか：`{value}`")),
                    }
                }
                "align" | "start" | "end" | "first" => self.style = paragraph_style(item, self.style)?,
                _ => {
                    // `subfamily` などは副題の書体、`family` などは見出しの書体。
                    let (face_key, sub) = match key.strip_prefix("sub") {
                        Some(k) => (k, true),
                        None => (key, false),
                    };
                    let mut d = StyleDelta::default();
                    if !d.read(face_key, value, StyleKeys::FaceOnly, &Default::default())? {
                        return Err(format!("見出しの知らないキー：`{key}`"));
                    }
                    let face = if sub { &mut self.subface } else { &mut self.face };
                    *face = face.then(&d)?;
                }
            }
        }
        if try_add(self.style.start_indent, self.subindent).is_none() {
            return Err("副題の下げ（`subindent`）と見出しの字下げ（`start`）の単位が違う".into());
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
        style: {
            let mut s = ParagraphStyle::default();
            (s.align, s.start_indent) = (align, start_indent);
            s
        },
        face: StyleDelta::default(),
        subsize: None,
        subindent: Length::Zw(Scaled(65536 * 2)),
        subface: StyleDelta::default(),
        subgap: None,
        offset: None,
        form: HeadingForm::Block,
        punct: HeadingPunctuation::Normal,
        afterlines: None,
        textlines: None,
        contents: true,
    }
}

/// 字下げの和。足せない単位の組（[`HeadingSpec::apply`] で誤りにしてある）は `None`。
fn try_add(a: Length, b: Length) -> Option<Length> {
    let zero = |l: Length| l == Length::Abs(waritsuke_core::Sp::ZERO);
    match (a, b) {
        (Length::Zw(x), Length::Zw(y)) => Some(Length::Zw(Scaled(x.0 + y.0))),
        (Length::Zh(x), Length::Zh(y)) => Some(Length::Zh(Scaled(x.0 + y.0))),
        (Length::Em(x), Length::Em(y)) => Some(Length::Em(Scaled(x.0 + y.0))),
        (Length::Ex(x), Length::Ex(y)) => Some(Length::Ex(Scaled(x.0 + y.0))),
        (Length::Abs(x), Length::Abs(y)) => Some(Length::Abs(x + y)),
        (a, b) if zero(a) => Some(b),
        (a, b) if zero(b) => Some(a),
        _ => None,
    }
}
