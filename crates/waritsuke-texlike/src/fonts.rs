//! フォントの指定（パスか名前）と、その読み込み。
//!
//! フロントマターのフォントの値は、パスかフォントの名前（ファミリー名か PostScript 名）。`/`・`\` を含むか、
//! 拡張子が `.otf`・`.ttf`・`.ttc`・`.otc` ならパス、それ以外は名前とする。引用符で囲んだ値の後ろには、
//! 空白で区切って次のものを書ける：
//!
//! - 太さ（名前のときだけ）：`100`〜`900` の数、または `thin`・`extralight`・`light`・`regular`・`medium`・
//!   `semibold`・`bold`・`extrabold`・`black`。既定は `regular`（400）。
//! - `italic`（名前のときだけ）。
//! - 字の範囲（`override`・`fallback` のときだけ）：`U+3041-309F` や `U+2014` の形。
//!
//! 引用符で囲まない値でも、末尾の範囲・`italic`・名前の太さは指定として読む（数の太さは、名前の一部と
//! 区別できないので、引用符で囲んだ値の後ろだけに書ける）。
//!
//! ```text
//! jafont = "Noto Serif CJK JP" bold
//! font = fonts/latin.otf
//! override = "游築五号仮名" U+3041-309F U+30A1-30FA
//! fallback = "Noto Sans Symbols 2", "Noto Color Emoji" U+1F300-1FAFF
//! ```
//!
//! 名前は、組版の入力を作るとき（[`crate::Manuscript::into_document`] に渡す読み込みの関数）に、システムの
//! フォントから探す（[`SystemFonts`]）。組版のコアはフォントの中身だけを受け取る。

use std::fmt;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::OnceLock;

use waritsuke_core::{FontData, FontShape, FontWeight, FontWidth, Script};

/// フォントの指定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontSpec {
    /// フォントのファイルのパス（原稿の位置からの相対パスか、絶対パス）。
    Path(String),
    /// システムのフォントの名前（ファミリー名か PostScript 名）。`weight` は CSS の太さ（100〜900）。
    Name { name: String, weight: u16, italic: bool },
}

impl fmt::Display for FontSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontSpec::Path(p) => write!(f, "`{p}`"),
            FontSpec::Name { name, weight, italic } => {
                write!(f, "\"{name}\"（太さ {weight}{}）", if *italic { "、italic" } else { "" })
            }
        }
    }
}

/// 上書き・代替のフォントの指定一つ。`chars` が `None` なら全部の字。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleSpec {
    pub font: FontSpec,
    pub chars: Option<Vec<RangeInclusive<char>>>,
}

/// フロントマターのフォントの値（`jafont`・`font`）を読む。
pub(crate) fn parse_font(value: &str) -> Result<FontSpec, String> {
    let rule = parse_item(value, false)?;
    Ok(rule.font)
}

/// 書体のファミリーに属するフォント一つ（`face`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FaceSpec {
    pub family: String,
    pub script: Script,
    pub weight: FontWeight,
    pub width: FontWidth,
    pub shape: FontShape,
    pub font: FontSpec,
}

/// `face` の値：`ファミリー 文字の種類 [太さ] [italic|oblique] [width=幅] フォント`。文字の種類は `ja`（和文）か
/// `latin`（欧文）。太さ・形はそのフォントの書体を宣言する（名前のフォントは、この太さ・形で探す）。
///
/// ```text
/// face = sans ja "Noto Sans CJK JP"
/// face = sans latin bold "Noto Sans"
/// face = mono latin italic width=75 fonts/mono-ci.otf
/// ```
pub(crate) fn parse_face(value: &str) -> Result<FaceSpec, String> {
    let (family, rest) = next_word(value);
    if family.is_empty() || family.starts_with('"') {
        return Err(format!("`face` の先頭はファミリーの名前：`{value}`"));
    }
    let (script, mut rest) = next_word(rest);
    let script = match script {
        "ja" => Script::Ja,
        "latin" => Script::Latin,
        _ => return Err(format!("`face` の文字の種類は `ja` か `latin`：`{script}`")),
    };
    let (mut weight, mut width, mut shape) = (FontWeight::REGULAR, FontWidth::NORMAL, FontShape::Upright);
    loop {
        let (w, after) = next_word(rest);
        if let Some(n) = w.strip_prefix("width=") {
            width = FontWidth(
                n.parse().ok().filter(|n| (50..=200).contains(n)).ok_or_else(|| format!("幅は 50〜200：`{w}`"))?,
            );
        } else if w == "italic" {
            shape = FontShape::Italic;
        } else if w == "oblique" {
            shape = FontShape::Oblique;
        } else if let Some(n) = parse_weight(w) {
            weight = FontWeight(n);
        } else {
            break;
        }
        rest = after;
    }
    let mut font = parse_font(rest)?;
    if let FontSpec::Name { weight: w, italic, .. } = &mut font {
        *w = weight.0;
        *italic = shape != FontShape::Upright;
    }
    // `rm` は主のファミリー（`jafont`・`font` と同じ、名前の空のファミリー。`\textstyle` の `family=rm` と同じ）。
    let family = if family == "rm" { String::new() } else { family.to_owned() };
    Ok(FaceSpec { family, script, weight, width, shape, font })
}

/// 先頭の空白で区切った語と、その後ろ（前の空白を除く）。
fn next_word(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    (&s[..end], s[end..].trim_start())
}

/// `override` の値（フォント一つと範囲）を読む。
pub(crate) fn parse_rule(value: &str) -> Result<RuleSpec, String> {
    parse_item(value, true)
}

/// `fallback` の値（カンマで区切った並び）を読む。
pub(crate) fn parse_rules(value: &str) -> Result<Vec<RuleSpec>, String> {
    let mut items = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (i, c) in value.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                items.push(&value[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&value[start..]);
    items.into_iter().map(|item| parse_item(item.trim(), true)).collect()
}

/// フォントの値一つ。引用符で囲まなければ、末尾の空白で区切った語のうち、字の範囲・`italic`・太さの名前
/// （数でない太さ）の語を指定として除き、残りの全体をパスか名前とする（`Noto Sans Symbols 2` の `2` は名前）。
fn parse_item(value: &str, ranges: bool) -> Result<RuleSpec, String> {
    let (text, rest) = match value.strip_prefix('"') {
        Some(v) => v.split_once('"').ok_or_else(|| format!("引用符が閉じていない：`{value}`"))?,
        None => {
            let mut text = value;
            while let Some((head, word)) = text.rsplit_once(char::is_whitespace) {
                let option = word.starts_with("U+") || word == "italic" || named_weight(word).is_some();
                if !option {
                    break;
                }
                text = head.trim_end();
            }
            (text, &value[text.len()..])
        }
    };
    if text.is_empty() {
        return Err("フォントの指定が空".into());
    }
    let (mut weight, mut italic, mut chars) = (None, false, Vec::new());
    for word in rest.split_whitespace() {
        if let Some(hex) = word.strip_prefix("U+").or_else(|| word.strip_prefix("u+")) {
            if !ranges {
                return Err(format!("字の範囲は `override`・`fallback` だけに書ける：`{word}`"));
            }
            chars.push(parse_range(hex).ok_or_else(|| format!("字の範囲が正しくない：`{word}`"))?);
        } else if word == "italic" {
            italic = true;
        } else if let Some(w) = parse_weight(word) {
            if weight.replace(w).is_some() {
                return Err(format!("太さが二度指定された：`{value}`"));
            }
        } else {
            return Err(format!("フォントの指定の知らない語：`{word}`"));
        }
    }
    let font = if is_path(text) {
        if weight.is_some() || italic {
            return Err(format!("パスのフォントには太さ・italic を指定できない：`{value}`"));
        }
        FontSpec::Path(text.to_owned())
    } else {
        FontSpec::Name { name: text.to_owned(), weight: weight.unwrap_or(400), italic }
    };
    Ok(RuleSpec { font, chars: (!chars.is_empty()).then_some(chars) })
}

fn is_path(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    text.contains(['/', '\\']) || [".otf", ".ttf", ".ttc", ".otc"].iter().any(|e| lower.ends_with(e))
}

fn parse_weight(word: &str) -> Option<u16> {
    named_weight(word).or_else(|| word.parse::<u16>().ok().filter(|w| (1..=1000).contains(w)))
}

fn named_weight(word: &str) -> Option<u16> {
    let named = [
        ("thin", 100),
        ("extralight", 200),
        ("light", 300),
        ("regular", 400),
        ("normal", 400),
        ("medium", 500),
        ("semibold", 600),
        ("bold", 700),
        ("extrabold", 800),
        ("black", 900),
    ];
    named.iter().find(|(n, _)| *n == word).map(|&(_, w)| w)
}

/// `3041-309F` か `2014`（`U+` の後ろ）。
fn parse_range(hex: &str) -> Option<RangeInclusive<char>> {
    let char_of = |h: &str| u32::from_str_radix(h.strip_prefix("U+").unwrap_or(h), 16).ok().and_then(char::from_u32);
    let (a, b) = hex.split_once('-').unwrap_or((hex, hex));
    let (a, b) = (char_of(a)?, char_of(b)?);
    (a <= b).then_some(a..=b)
}

/// フォントを読み込めない。
#[derive(Debug)]
pub struct FontError {
    pub font: FontSpec,
    pub message: String,
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}：{}", self.font, self.message)
    }
}

impl std::error::Error for FontError {}

/// パスのフォントをファイルから、名前のフォントをシステムのフォントから読み込む。
///
/// システムのフォントの一覧は、初めて名前を引くときに一度だけ作り、以後は使い回す（フォントを足しても、作り
/// 直すまで見えない）。一覧はファイルに書いておき（[`SystemFonts::write_index`]）、次の起動で読める
/// （[`SystemFonts::read_index`]）。[`SystemFonts::clear`] で捨てると、次に名前を引くときに作り直す。
#[derive(Default)]
pub struct SystemFonts {
    db: OnceLock<fontdb::Database>,
}

impl SystemFonts {
    pub const fn new() -> SystemFonts {
        SystemFonts { db: OnceLock::new() }
    }

    /// システムのフォントの一覧（なければ作る）。
    fn db(&self) -> &fontdb::Database {
        self.db.get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            db
        })
    }

    /// 一覧（なければ作る）を `path` に書く。形式は行の並びの文字列（版つき）。ファイルの置き場所は呼び出し側が
    /// 決める（ふつうはアプリのキャッシュのフォルダ）。
    pub fn write_index(&self, path: &Path) -> std::io::Result<()> {
        crate::font_index::write(self.db(), path)
    }

    /// `path` に書いた一覧を読み、今の一覧と替える。フォントが足された・変わったなどで古ければ何もせず
    /// `false`（次に名前を引くときに作り直す。書き直すには [`SystemFonts::write_index`]）。
    pub fn read_index(&mut self, path: &Path) -> std::io::Result<bool> {
        let Some(db) = crate::font_index::read(path)? else { return Ok(false) };
        self.db = OnceLock::from(db);
        Ok(true)
    }

    /// メモリの一覧を捨てる（ファイルは消さない）。
    pub fn clear(&mut self) {
        self.db = OnceLock::new();
    }

    /// `font` を読み込む。パスは `base` からの相対パス（絶対パスならそのまま）。名前は、ファミリー名が一致する
    /// フォントのうち太さ・italic の最も近いもの（CSS のフォントの選び方）、なければ PostScript 名が一致する
    /// もの。
    pub fn load(&self, font: &FontSpec, base: &Path) -> Result<FontData, FontError> {
        let fail = |message: String| FontError { font: font.clone(), message };
        match font {
            FontSpec::Path(p) => std::fs::read(base.join(p)).map(FontData::new).map_err(|e| fail(e.to_string())),
            FontSpec::Name { name, weight, italic } => {
                let db = self.db();
                let query = fontdb::Query {
                    families: &[fontdb::Family::Name(name)],
                    weight: fontdb::Weight(*weight),
                    stretch: fontdb::Stretch::Normal,
                    style: if *italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
                };
                let id = db
                    .query(&query)
                    .or_else(|| db.faces().find(|f| f.post_script_name == *name).map(|f| f.id))
                    .ok_or_else(|| fail("この名前のフォントがシステムにない".into()))?;
                db.with_face_data(id, |data, index| FontData::with_index(data.to_vec(), index))
                    .ok_or_else(|| fail("フォントのファイルを読めない".into()))
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn name(n: &str, weight: u16, italic: bool) -> FontSpec {
        FontSpec::Name { name: n.into(), weight, italic }
    }

    #[test]
    fn paths_and_names() {
        assert_eq!(parse_font("fonts/ja.otf"), Ok(FontSpec::Path("fonts/ja.otf".into())));
        assert_eq!(parse_font("\"ja.TTC\""), Ok(FontSpec::Path("ja.TTC".into())));
        assert_eq!(parse_font("Noto Serif CJK JP"), Ok(name("Noto Serif CJK JP", 400, false)));
        assert_eq!(parse_font("Noto Sans Symbols 2 bold"), Ok(name("Noto Sans Symbols 2", 700, false)));
        assert_eq!(parse_font("\"Noto Serif CJK JP\" bold italic"), Ok(name("Noto Serif CJK JP", 700, true)));
        assert_eq!(parse_font("\"A\" 300"), Ok(name("A", 300, false)));
        assert!(parse_font("\"a.otf\" bold").is_err());
        assert!(parse_font("\"A\" U+3041").is_err());
        assert!(parse_font("\"A\" heavy").is_err());
        assert!(parse_font("\"A").is_err());
    }

    #[test]
    fn rules() {
        let r = parse_rule("\"Kana\" U+3041-309F U+30FC").unwrap();
        assert_eq!(r.font, name("Kana", 400, false));
        assert_eq!(r.chars, Some(vec!['\u{3041}'..='\u{309F}', '\u{30FC}'..='\u{30FC}']));
        assert_eq!(parse_rule("d.otf U+30-39").unwrap().chars, Some(vec!['0'..='9']));
        let rs = parse_rules("\"A, B\", sym.otf, \"C\" U+1F300-1FAFF").unwrap();
        assert_eq!(rs.len(), 3);
        assert_eq!(rs[0].font, name("A, B", 400, false));
        assert_eq!(rs[1].font, FontSpec::Path("sym.otf".into()));
        assert_eq!(rs[2].chars, Some(vec!['\u{1F300}'..='\u{1FAFF}']));
        assert!(parse_rule("\"A\" U+309F-3041").is_err());
    }

    #[test]
    fn faces() {
        let f = parse_face("sans latin bold italic \"Noto Sans\"").unwrap();
        assert_eq!(
            (f.family.as_str(), f.script, f.weight, f.shape),
            ("sans", Script::Latin, FontWeight::BOLD, FontShape::Italic)
        );
        assert_eq!(f.font, name("Noto Sans", 700, true));
        let f = parse_face("mono ja width=75 fonts/m.otf").unwrap();
        assert_eq!(
            (f.width, f.weight, f.font),
            (FontWidth(75), FontWeight::REGULAR, FontSpec::Path("fonts/m.otf".into()))
        );
        assert!(parse_face("sans greek \"A\"").is_err());
        assert!(parse_face("\"A\"").is_err());
        assert!(parse_face("sans ja bold fonts/a.otf").is_ok());
    }
}
