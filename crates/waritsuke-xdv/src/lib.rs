//! 組んだ結果（[`Layout`]）を XeTeX の XDV（ID 7）に書く。XDV は xdvipdfmx（TeX Live の `xdvipdfmx`）で PDF に
//! なる。形の仕様は DVItype と XeTeX の書き出しに従う。
//!
//! - 字形：ファイルのフォントの定義（XDV の 252）と、文字列付きの字形の並び（254。PDF の文字の情報に使われる）。
//!   フォントのファイルの場所は [`Resources::font_path`] が決める（[`Files`] は、フォントのバイト列を
//!   ディレクトリに書き出す）。時計回りの 90° 回転（縦組の欧文）と倍率（縦中横）は `pdf:btrans` で字形ごとに
//!   かける。
//! - 罫は DVI の `put_rule`、線分と波線は `pdf:content`、外部オブジェクトは `pdf:image`（PNG・JPEG・PDF など、
//!   xdvipdfmx が読めるもの）。紙の大きさは `pdf:pagesize`、色は `color push`・`color pop`。
//! - リンクの構造の節（[`SpecialRole::Link`]）は、行ごとの断片を `pdf:ann` のリンクの注釈にする。鍵が `scheme:` で
//!   始まれば URI、アンカーの名前（[`Layout::anchors`]）ならそのページへ飛ぶ。
//!
//! 不透明度・字の輪郭の線・外部オブジェクトの切り抜きは書かず、[`Warning`] で知らせる。
//!
//! ```no_run
//! # fn f(layout: &waritsuke_core::Layout) -> Result<(), Box<dyn std::error::Error>> {
//! let mut files = waritsuke_xdv::Files::new("out/fonts", "manuscript-dir");
//! let xdv = waritsuke_xdv::write(layout, &mut files)?;
//! std::fs::write("out/doc.xdv", &xdv.bytes)?;
//! // xdvipdfmx -o out/doc.pdf out/doc.xdv
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]

mod dvi;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::PathBuf;

use waritsuke_core::{
    Color, DisplayItem, FontData, FontId, GlyphRun, Layout, Page, Paint, Rotation, Scaled, Sp, SpecialRole,
};

use dvi::Dvi;

/// DVI の原点（紙の左上から右へ 1 in、下へ 1 in。xdvipdfmx の既定）。1 in = 72.27 pt。
const INCH: i64 = 4_736_287;

/// 書き出しに要るファイル。
pub trait Resources {
    /// フォントのファイルのパス（xdvipdfmx が開く。255 バイトまで）。フォントの集合の何番目かは
    /// [`FontData::index`] で別に書く。
    fn font_path(&mut self, font: &FontData) -> io::Result<PathBuf>;
    /// 外部オブジェクトの鍵（[`waritsuke_core::PlacedObject::key`]）の画像のファイル。`None` なら置かない
    /// （[`Warning::ObjectMissing`]）。
    fn object_path(&mut self, key: &str) -> Option<PathBuf>;
}

/// ファイルに置く [`Resources`]：フォントは `fonts` のディレクトリに、中身のハッシュの名前で書き出す（同じ名前の
/// ファイルがあれば書かない）。外部オブジェクトの鍵は `objects` からの相対パス（絶対パスはそのまま）。
#[derive(Clone, Debug)]
pub struct Files {
    fonts: PathBuf,
    objects: PathBuf,
}

impl Files {
    pub fn new(fonts: impl Into<PathBuf>, objects: impl Into<PathBuf>) -> Files {
        Files { fonts: fonts.into(), objects: objects.into() }
    }
}

impl Resources for Files {
    fn font_path(&mut self, font: &FontData) -> io::Result<PathBuf> {
        let bytes = font.bytes();
        let ext = match bytes.get(..4) {
            Some(b"ttcf") => "ttc",
            Some(b"OTTO") => "otf",
            _ => "ttf",
        };
        let path = self.fonts.join(format!("{:032x}.{ext}", font.id().value()));
        if !path.exists() {
            std::fs::create_dir_all(&self.fonts)?;
            std::fs::write(&path, bytes)?;
        }
        Ok(path)
    }

    fn object_path(&mut self, key: &str) -> Option<PathBuf> {
        let path = self.objects.join(key);
        path.is_file().then_some(path)
    }
}

/// 書き出した XDV。
#[derive(Clone, Debug)]
pub struct Xdv {
    pub bytes: Vec<u8>,
    /// 書けなかったもの（ページの順）。
    pub warnings: Vec<Warning>,
}

/// 書けなかったもの。`page` はページの番号（0 から）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Warning {
    /// 不透明度（1 より小さい塗り・線）を書かず、不透明にした。
    Transparency { page: usize },
    /// 字の輪郭の線を書かなかった。
    TextStroke { page: usize },
    /// 外部オブジェクトのファイルがない。
    ObjectMissing { page: usize, key: String },
    /// 外部オブジェクトの切り抜き（途中で断つもの）をせず、全体を置いた。
    ObjectClip { page: usize, key: String },
    /// リンクの鍵が URI でもアンカーの名前でもない。
    LinkTarget { page: usize, key: String },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::Transparency { page } => write!(f, "{} ページ：不透明度は書かない", page + 1),
            Warning::TextStroke { page } => write!(f, "{} ページ：字の輪郭の線は書かない", page + 1),
            Warning::ObjectMissing { page, key } => write!(f, "{} ページ：外部オブジェクトがない：{key}", page + 1),
            Warning::ObjectClip { page, key } => {
                write!(f, "{} ページ：外部オブジェクトを切り抜かずに置いた：{key}", page + 1)
            }
            Warning::LinkTarget { page, key } => write!(f, "{} ページ：リンクの行き先がない：{key}", page + 1),
        }
    }
}

/// 書き出しの誤り。
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// フォントのファイルを用意できなかった。
    Io(io::Error),
    /// フォントのパスが 255 バイトより長い（XDV のフォントの定義に入らない）。
    FontPath(PathBuf),
    /// 表示リストの字形の並びのフォントが [`Layout::fonts`] にない。
    UnknownFont(FontId),
    /// 字形の番号が 65535 より大きい（XDV の字形は 16 ビット）。
    GlyphId(u32),
    /// 位置が XDV の 32 ビットに入らない。
    Position(Sp),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "フォントのファイル：{e}"),
            Error::FontPath(p) => write!(f, "フォントのパスが 255 バイトより長い：{}", p.display()),
            Error::UnknownFont(id) => write!(f, "表示リストにないフォント：{:032x}", id.value()),
            Error::GlyphId(id) => write!(f, "字形の番号が 16 ビットに入らない：{id}"),
            Error::Position(sp) => write!(f, "位置が 32 ビットに入らない：{} sp", sp.0),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

/// 組んだ結果を XDV に書く。
pub fn write(layout: &Layout, resources: &mut dyn Resources) -> Result<Xdv, Error> {
    let mut w = Writer { layout, resources, dvi: Dvi::new(), fonts: HashMap::new(), warnings: Vec::new(), page: 0 };
    for (n, page) in layout.pages.iter().enumerate() {
        w.page = n;
        w.page_out(page)?;
    }
    Ok(Xdv { bytes: w.dvi.finish(), warnings: w.warnings })
}

struct Writer<'a> {
    layout: &'a Layout,
    resources: &'a mut dyn Resources,
    dvi: Dvi,
    /// 定義したフォント（フォントと字の大きさ）の番号。
    fonts: HashMap<(FontId, Sp), i32>,
    warnings: Vec<Warning>,
    page: usize,
}

/// DVI の 32 ビットの長さ。
fn unit(sp: Sp) -> Result<i32, Error> {
    i32::try_from(sp.0).map_err(|_| Error::Position(sp))
}

/// TeX の pt（special の寸法）。
fn pt(sp: Sp) -> String {
    num(sp.0 as f64 / 65536.0)
}

/// PDF の bp（`pdf:content` の座標）。
fn bp(sp: Sp) -> String {
    num(sp.0 as f64 / 65536.0 * 72.0 / 72.27)
}

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_owned() } else { s.to_owned() }
}

fn ratio(s: Scaled) -> String {
    num(f64::from(s.0) / 65536.0)
}

/// PDF の文字列（括弧で囲む）の中身。
fn pdf_string(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '(' | ')' | '\\' => vec!['\\', c],
            _ => vec![c],
        })
        .collect()
}

impl Writer<'_> {
    /// 紙の上の位置 (x, y) に移る（`push` を一つ積む。[`Dvi::pop`] で戻す）。
    fn at(&mut self, x: Sp, y: Sp) -> Result<(), Error> {
        self.dvi.push();
        self.dvi.right(unit(Sp(x.0 - INCH))?);
        self.dvi.down(unit(Sp(y.0 - INCH))?);
        Ok(())
    }

    /// 塗り・線の色の、`color push` の指定（`None` は既定の黒）。
    fn color_spec(&mut self, paint: Option<Paint>) -> Option<String> {
        let p = paint?;
        if p.alpha.0 < Scaled::ONE.0 {
            self.warn(Warning::Transparency { page: self.page });
        }
        let entry = self.layout.colors.get(p.color.0 as usize)?;
        Some(match &entry.canon {
            Color::Gray(g) => format!("gray {}", ratio(*g)),
            Color::Cmyk { c, m, y, k } => format!("cmyk {} {} {} {}", ratio(*c), ratio(*m), ratio(*y), ratio(*k)),
            _ => {
                let [r, g, b] = entry.apocrypha.srgb;
                format!("rgb {} {} {}", ratio(r), ratio(g), ratio(b))
            }
        })
    }

    /// PDF の線の色の演算子（`pdf:content` の中）。
    fn stroke_op(&mut self, paint: Option<Paint>) -> String {
        match self.color_spec(paint) {
            None => "0 G".to_owned(),
            Some(spec) => {
                let (space, values) = spec.split_once(' ').unwrap_or((&spec, ""));
                let op = match space {
                    "gray" => "G",
                    "cmyk" => "K",
                    _ => "RG",
                };
                format!("{values} {op}")
            }
        }
    }

    fn warn(&mut self, w: Warning) {
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    /// `paint` の色で `body` を書く。
    fn colored(
        &mut self,
        paint: Option<Paint>,
        body: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let spec = self.color_spec(paint);
        if let Some(s) = &spec {
            self.dvi.special(&format!("color push {s}"));
        }
        body(self)?;
        if spec.is_some() {
            self.dvi.special("color pop");
        }
        Ok(())
    }

    fn page_out(&mut self, page: &Page) -> Result<(), Error> {
        self.dvi.bop(unit(page.width)?, unit(page.height)?);
        self.dvi.special(&format!("pdf:pagesize width {}pt height {}pt", pt(page.width), pt(page.height)));
        if page.color.is_some() {
            self.colored(page.color, |w| {
                w.at(Sp(0), page.height)?;
                w.dvi.put_rule(unit(page.height)?, unit(page.width)?);
                w.dvi.pop();
                Ok(())
            })?;
        }
        for item in page.primitives() {
            self.item(item)?;
        }
        self.links()?;
        self.dvi.eop();
        Ok(())
    }

    fn item(&mut self, item: &DisplayItem) -> Result<(), Error> {
        match item {
            DisplayItem::Glyphs(run) => self.glyphs(run),
            DisplayItem::Rule(r) => {
                let rect = r.rect;
                if rect.width.0 <= 0 || rect.height.0 <= 0 {
                    return Ok(());
                }
                self.colored(r.fill, |w| {
                    w.at(rect.x, Sp(rect.y.0 + rect.height.0))?;
                    w.dvi.put_rule(unit(rect.height)?, unit(rect.width)?);
                    w.dvi.pop();
                    Ok(())
                })
            }
            DisplayItem::Line(l) => {
                let color = self.stroke_op(l.stroke);
                let (dx, dy) = (Sp(l.to.0.0 - l.from.0.0), Sp(l.from.1.0 - l.to.1.0));
                let path = format!("0 0 m {} {} l", bp(dx), bp(dy));
                self.stroke_path(l.from, &color, l.thickness, &path)
            }
            DisplayItem::Wave(wave) => {
                let points = wave.centerline();
                let Some(&first) = points.first() else { return Ok(()) };
                let color = self.stroke_op(wave.stroke);
                let mut path = String::new();
                for (k, &(x, y)) in points.iter().enumerate() {
                    let op = if k == 0 { "m" } else { "l" };
                    path += &format!("{} {} {op} ", bp(Sp(x.0 - first.0.0)), bp(Sp(first.1.0 - y.0)));
                }
                self.stroke_path(first, &color, wave.thickness, path.trim_end())
            }
            DisplayItem::Object(o) => {
                let Some(path) = self.resources.object_path(&o.key) else {
                    self.warn(Warning::ObjectMissing { page: self.page, key: o.key.clone() });
                    return Ok(());
                };
                if o.clip.is_some() {
                    self.warn(Warning::ObjectClip { page: self.page, key: o.key.clone() });
                }
                let r = o.rect;
                self.at(r.x, Sp(r.y.0 + r.height.0))?;
                self.dvi.special(&format!(
                    "pdf:image width {}pt height {}pt ({})",
                    pt(r.width),
                    pt(r.height),
                    pdf_string(&path.to_string_lossy())
                ));
                self.dvi.pop();
                Ok(())
            }
            // 後の版で足す要素は書かない。
            _ => Ok(()),
        }
    }

    /// `from` を原点に、PDF の座標（bp、上が正）の道 `path` を線で引く。
    fn stroke_path(&mut self, from: (Sp, Sp), color: &str, thickness: Sp, path: &str) -> Result<(), Error> {
        self.at(from.0, from.1)?;
        self.dvi.special(&format!("pdf:content {color} {} w 0 J {path} S", bp(thickness)));
        self.dvi.pop();
        Ok(())
    }

    /// フォントと字の大きさの番号（はじめて使うときに定義する）。
    fn font(&mut self, run: &GlyphRun) -> Result<i32, Error> {
        if let Some(&n) = self.fonts.get(&(run.font, run.size)) {
            return Ok(n);
        }
        let font = self.layout.fonts.iter().find(|f| f.id() == run.font).ok_or(Error::UnknownFont(run.font))?;
        let path = self.resources.font_path(font)?;
        let bytes = path.as_os_str().as_encoded_bytes();
        if bytes.len() > 255 {
            return Err(Error::FontPath(path));
        }
        let n = self.fonts.len() as i32;
        self.dvi.define_font(n, unit(run.size)?, bytes, font.index());
        self.fonts.insert((run.font, run.size), n);
        Ok(n)
    }

    fn glyphs(&mut self, run: &GlyphRun) -> Result<(), Error> {
        let Some(first) = run.glyphs.first() else { return Ok(()) };
        if run.stroke.is_some() {
            self.warn(Warning::TextStroke { page: self.page });
        }
        let font = self.font(run)?;
        let id = |k: usize| u16::try_from(run.glyphs[k].id).map_err(|_| Error::GlyphId(run.glyphs[k].id));
        let plain = run.rotation == Rotation::Upright && run.x_scale == Scaled::ONE && run.y_scale == Scaled::ONE;
        self.colored(run.fill, |w| {
            w.dvi.select_font(font);
            if plain {
                // 並び全体を一つの命令に：最初の字形の原点から相対の位置。
                let (x0, y0) = (first.x, first.y);
                let mut glyphs = Vec::with_capacity(run.glyphs.len());
                for (k, g) in run.glyphs.iter().enumerate() {
                    glyphs.push((unit(Sp(g.x.0 - x0.0))?, unit(Sp(g.y.0 - y0.0))?, id(k)?));
                }
                let text: Vec<u16> = run.text.encode_utf16().collect();
                w.at(x0, y0)?;
                w.dvi.glyphs(&text, &glyphs);
                w.dvi.pop();
                return Ok(());
            }
            // 回転・倍率は字形ごとに、字形の原点を中心にかける（PDF の行列。上が正）。
            let (sx, sy) = (ratio(run.x_scale), ratio(run.y_scale));
            let matrix = match run.rotation {
                Rotation::Upright => format!("{sx} 0 0 {sy}"),
                Rotation::Clockwise90 => format!("0 -{sx} {sy} 0"),
            };
            for (k, g) in run.glyphs.iter().enumerate() {
                let text: Vec<u16> = run.glyph_text(k).encode_utf16().collect();
                w.at(g.x, g.y)?;
                w.dvi.special(&format!("pdf:btrans matrix {matrix} 0 0"));
                w.dvi.glyphs(&text, &[(0, 0, id(k)?)]);
                w.dvi.special("pdf:etrans");
                w.dvi.pop();
            }
            Ok(())
        })
    }

    /// このページのリンクの注釈。
    fn links(&mut self) -> Result<(), Error> {
        let n = self.page as u32;
        for s in &self.layout.specials {
            if s.role != SpecialRole::Link {
                continue;
            }
            let frags: Vec<_> = s.fragments.iter().filter(|f| f.0 == n).map(|f| f.1).collect();
            if frags.is_empty() {
                continue;
            }
            let action = if s.key.split_once(':').is_some_and(|(scheme, _)| is_scheme(scheme)) {
                format!("/A << /S /URI /URI ({}) >>", pdf_string(&s.key))
            } else if let Some(a) = self.layout.anchors.iter().find(|a| a.name == s.key) {
                format!("/Dest [@page{} /XYZ null null null]", a.page + 1)
            } else {
                self.warn(Warning::LinkTarget { page: self.page, key: s.key.clone() });
                continue;
            };
            for r in frags {
                self.at(r.x, Sp(r.y.0 + r.height.0))?;
                self.dvi.special(&format!(
                    "pdf:ann width {}pt height {}pt depth 0pt << /Type /Annot /Subtype /Link /Border [0 0 0] {action} >>",
                    pt(r.width),
                    pt(r.height)
                ));
                self.dvi.pop();
            }
        }
        Ok(())
    }
}

/// URI の scheme（RFC 3986：英字で始まり、英数字・`+`・`-`・`.`）。
fn is_scheme(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic())
        && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
