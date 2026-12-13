//! フォントの読み込みと整形。
//!
//! 整形は harfrust（HarfBuzz の Rust 版）で行う。値はフォントの単位のまま返し、sp への換算は
//! [`Face::to_sp`] の一か所で行う。字ごとのフォントの選択（上書き・代替のフォント）は [`Fonts`] で行う。

use std::collections::HashMap;

use crate::doc::InlineStyle;
use crate::font::{FontData, FontId};
use crate::length::{Sp, xn_over_d};
use crate::settings::{FontSet, FontShape, FontWeight, FontWidth, Script};

/// 読み込んだフォント。
pub(crate) struct Face {
    font: harfrust::Font,
    upem: i64,
    /// 字の高さの方向の上端・下端（フォントの単位。下端は負）。OS/2 の typo、なければ hhea。
    ascender: i64,
    descender: i64,
    /// x の高さ（フォントの単位）。OS/2 になければ em の半分。
    x_height: i64,
    /// 下付き・上付きの（字の大きさ、基準線からの距離）（フォントの単位。下付きは下へ、上付きは上へ正）。
    /// OS/2 の値、なければ（0.6 em、0.075 em）・（0.6 em、0.35 em）。
    scripts: [(i64, i64); 2],
}

/// 整形の方向。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Flow {
    /// 横書き（左から右）。横組の全部と、縦組の欧文（回転して置く）。
    Horizontal,
    /// 縦書き（上から下）。縦組の和文。`vert`・`vrt2` が適用される。
    Vertical,
}

/// 整形した字形一つ。値は、その字形のフォント（`face`）の単位。
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
    pub face: FaceSel,
    pub gid: u32,
    /// 整形した文字列の中のバイト位置（クラスタの先頭）。
    pub cluster: u32,
    /// 字送りの方向の送り幅（縦書きなら下向きを正にした値）。
    pub advance: i64,
    /// HarfBuzz の字形の位置のずれ（y は上向きが正）。
    pub x_offset: i64,
    pub y_offset: i64,
}

impl Face {
    pub fn load(data: &FontData) -> Option<Face> {
        let font = data.to_font()?;
        let m = font.metrics();
        let upem = i64::from(m.units_per_em);
        let line = m.typo_line.or(m.hhea_line)?;
        // 48.16 の固定小数点を、フォントの単位の整数に丸める。
        let (ascender, descender) = (line.ascender.round().to_bits() >> 16, line.descender.round().to_bits() >> 16);
        let x_height = m.x_height.map_or(upem / 2, |x| x.round().to_bits() >> 16);
        let style = font.style_metrics();
        let script = |m: Option<&harfrust::font::metrics::ScriptMetrics>, offset: i64| {
            m.map(|m| (m.y_size.round().to_bits() >> 16, m.y_offset.round().to_bits() >> 16))
                .filter(|&(size, _)| size > 0)
                .unwrap_or((upem * 3 / 5, upem * offset / 1000))
        };
        let scripts = [script(style.subscript.as_ref(), 75), script(style.superscript.as_ref(), 350)];
        Some(Face { font, upem, ascender, descender, x_height, scripts })
    }

    /// フォントの単位の値を、字の大きさ `size` のときの sp にする。0 の方向へ切り捨てる。
    pub fn to_sp(&self, units: i64, size: Sp) -> Sp {
        Sp(xn_over_d(units, size.0, self.upem))
    }

    pub fn ascender(&self) -> i64 {
        self.ascender
    }

    pub fn descender(&self) -> i64 {
        self.descender
    }

    pub fn x_height(&self) -> i64 {
        self.x_height
    }

    /// 下付き（`sup = false`）・上付きの（字の大きさ、基準線からの距離）（フォントの単位）。
    pub fn script(&self, sup: bool) -> (i64, i64) {
        self.scripts[usize::from(sup)]
    }

    /// フォントの単位の値の、em に対する比。
    pub fn ratio(&self, units: i64) -> crate::length::Scaled {
        crate::length::Scaled((units * 65536 / self.upem) as i32)
    }

    /// 字形の墨の枠の中心（フォントの単位、y は上向き）。字形に墨がなければ `None`。
    pub fn ink_center(&self, gid: u32) -> Option<(i64, i64)> {
        let e = harfrust::ShaperFont::new(&self.font).glyph_extents(harfrust::GlyphId::new(gid))?;
        if e.width == 0 || e.height == 0 {
            return None;
        }
        let (x, y) = (i64::from(e.x_bearing), i64::from(e.y_bearing));
        Some(((2 * x + i64::from(e.width)) / 2, (2 * y + i64::from(e.height)) / 2))
    }

    /// 字形の墨の枠（フォントの単位、y は上向き）：（左、上、幅、高さ）。高さは下向きなので負。墨がなければ
    /// `None`。
    pub fn ink_box(&self, gid: u32) -> Option<(i64, i64, i64, i64)> {
        let e = harfrust::ShaperFont::new(&self.font).glyph_extents(harfrust::GlyphId::new(gid))?;
        (e.width != 0 && e.height != 0)
            .then(|| (i64::from(e.x_bearing), i64::from(e.y_bearing), i64::from(e.width), i64::from(e.height)))
    }

    /// 文字列を整形する。`solid` なら和文として整形する：字の間のカーニング（`kern`・`vkrn`）を切り（ベタ組）、
    /// ダッシュ（U+2014）を全角の字形にする（`fwid`。JLReq は全角とするが、Adobe-Japan1 などのフォントは
    /// U+2014 をプロポーショナルの字形に当てる）。
    ///
    /// `sel` はこのフォントの [`Fonts`] の中の番号で、字形に記録する。
    /// `features` は、和文の指定の後に当てる OpenType の機能（[`crate::InlineStyle::features`]）。
    fn shape(
        &self,
        text: &str,
        flow: Flow,
        solid: bool,
        sel: FaceSel,
        features_in: &[crate::FontFeature],
    ) -> Vec<ShapedGlyph> {
        let shaper = harfrust::ShaperFont::new(&self.font);
        let mut buf = harfrust::Buffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        buf.set_direction(match flow {
            Flow::Horizontal => harfrust::Direction::LeftToRight,
            Flow::Vertical => harfrust::Direction::TopToBottom,
        });
        let mut features = Vec::new();
        if solid {
            features.push(harfrust::Feature::new(harfrust::Tag::new(b"kern"), 0, ..));
            features.push(harfrust::Feature::new(harfrust::Tag::new(b"vkrn"), 0, ..));
            for (i, _) in text.match_indices('\u{2014}') {
                features.push(harfrust::Feature::new(harfrust::Tag::new(b"fwid"), 1, i..i + '\u{2014}'.len_utf8()));
            }
        }
        features.extend(features_in.iter().map(|f| harfrust::Feature::new(harfrust::Tag::new(&f.tag), f.value, ..)));
        let options = harfrust::ShapeOptions::new().features(&features);
        harfrust::shape(&shaper, &mut buf, options).expect("整形に失敗した");
        buf.glyph_infos()
            .iter()
            .zip(buf.glyph_positions())
            .map(|(i, p)| ShapedGlyph {
                face: sel,
                gid: i.glyph_id,
                cluster: i.cluster,
                advance: match flow {
                    Flow::Horizontal => i64::from(p.x_advance),
                    Flow::Vertical => -i64::from(p.y_advance),
                },
                x_offset: i64::from(p.x_offset),
                y_offset: i64::from(p.y_offset),
            })
            .collect()
    }
}

/// 字形のフォント：[`Fonts`] の中の番号。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "cache", derive(serde::Serialize))]
#[cfg_attr(feature = "cache", derive(serde::Deserialize))]
pub(crate) struct FaceSel(u16);

impl FaceSel {
    /// 和文の主のフォント。
    pub const JA: FaceSel = FaceSel(0);
    /// 欧文の主のフォント。
    pub const LATIN: FaceSel = FaceSel(1);
}

/// 文書のフォント（[`FontSet`]）の読み込んだもの。字ごとのフォントを選んで整形する。
///
/// フォントの番号（[`FaceSel`]）は `ja`、`latin`、`overrides`、`fallback`、`faces` の順。
pub(crate) struct Fonts<'a> {
    set: &'a FontSet,
    faces: Vec<(&'a Face, FontId)>,
}

impl<'a> Fonts<'a> {
    /// `faces` には `set` の全部のフォントが読み込まれていること。
    pub fn new(set: &'a FontSet, faces: &'a HashMap<FontId, Face>) -> Fonts<'a> {
        let all = [&set.ja, &set.latin]
            .into_iter()
            .chain(set.overrides.iter().chain(&set.fallback).map(|r| &r.font))
            .chain(set.faces.iter().map(|f| &f.font));
        Fonts { set, faces: all.map(|f| (&faces[&f.id()], f.id())).collect() }
    }

    /// 数式の字形を描くフォント。
    pub fn math(&self) -> Option<FontId> {
        self.set.math.as_ref().map(crate::FontData::id)
    }

    /// 主のフォントを和文・欧文の主のフォントにした見え方。
    pub fn view(&self) -> FontView<'_> {
        FontView { fonts: self, ja: FaceSel::JA, latin: FaceSel::LATIN, features: &[] }
    }

    /// 書体 `style` の和文・欧文の主のフォントと、合うフォントがなく替えたときの説明。
    ///
    /// 候補は、`style` のファミリーで、その部分（和文・欧文）の書体（ファミリー `""` には文書の主のフォントを
    /// 含む）。ファミリーにその部分の書体がなければ、従属フォント（[`crate::FamilyLink`]）のファミリーから、それも
    /// なければファミリー `""` から選ぶ（ファミリーがどちらの部分にも
    /// なければ、その旨を返す）。候補のうち、シェイプが合うもの（和文では
    /// 問わない）、ウェイトが近いもの、幅が近いものの順に選ぶ（NFSS の代わりの書体の選び方に倣う）。
    pub fn select(&self, style: &InlineStyle) -> (FaceSel, FaceSel, Vec<crate::Message>) {
        let base = 2 + self.set.overrides.len() + self.set.fallback.len();
        let mut notes = Vec::new();
        // ファミリーが和文・欧文の片方にだけあるなら、もう片方は黙って主のファミリーで組む。
        // 従属するファミリーに書体があれば、従属の指定だけがあるファミリーも、あるものとする。
        let has_faces = |family: &str| self.set.faces.iter().any(|f| f.family == family);
        let known = style.family.is_empty()
            || has_faces(&style.family)
            || self.set.links.iter().any(|l| l.family == style.family && has_faces(&l.to));
        if !known {
            notes.push(crate::Message::FamilyMissing { family: style.family.clone() });
        }
        let mut pick = |script: Script, main: FaceSel| -> FaceSel {
            let faces = self.set.faces.iter().enumerate().filter(|(_, f)| f.script == script);
            let main_face = (main, "", FontWeight::REGULAR, FontWidth::NORMAL, FontShape::Upright);
            let all: Vec<(FaceSel, &str, FontWeight, FontWidth, FontShape)> = std::iter::once(main_face)
                .chain(faces.map(|(k, f)| {
                    let sel = FaceSel(u16::try_from(base + k).expect("フォントが多すぎる"));
                    (sel, f.family.as_str(), f.weight, f.width, f.shape)
                }))
                .collect();
            let has = |family: &str| all.iter().any(|f| f.1 == family);
            let family = match self.set.links.iter().find(|l| l.family == style.family && l.script == script) {
                Some(l) if !has(&style.family) => l.to.as_str(),
                _ => style.family.as_str(),
            };
            let in_family: Vec<_> = all.iter().filter(|f| f.1 == family).collect();
            let (family_ok, cands) = if in_family.is_empty() {
                (false, all.iter().filter(|f| f.1.is_empty()).collect())
            } else {
                (true, in_family)
            };
            let shape_cost = |s: FontShape| u32::from(script == Script::Latin && s != style.shape);
            let best = cands
                .into_iter()
                .min_by_key(|f| (shape_cost(f.4), f.2.0.abs_diff(style.weight.0), f.3.0.abs_diff(style.width.0)))
                .expect("主のフォントは常に候補");
            if family_ok && (shape_cost(best.4) > 0 || best.2 != style.weight || best.3 != style.width) {
                let wanted = crate::FaceRequest { weight: style.weight, width: style.width, shape: style.shape };
                let used = crate::FaceRequest { weight: best.2, width: best.3, shape: best.4 };
                notes.push(crate::Message::FaceMissing { script, wanted, used });
            }
            best.0
        };
        let ja = pick(Script::Ja, FaceSel::JA);
        let latin = pick(Script::Latin, FaceSel::LATIN);
        (ja, latin, notes)
    }

    pub fn face(&self, sel: FaceSel) -> &'a Face {
        self.faces[usize::from(sel.0)].0
    }

    pub fn id(&self, sel: FaceSel) -> FontId {
        self.faces[usize::from(sel.0)].1
    }

    /// 欧文の主のフォント（欧文の寸法の基準）。
    pub fn latin(&self) -> &'a Face {
        self.face(FaceSel::LATIN)
    }

    /// 字形一つの値（その字形のフォントの単位）を、字の大きさ `size` のときの sp にする。
    pub fn to_sp(&self, g: &ShapedGlyph, units: i64, size: Sp) -> Sp {
        self.face(g.face).to_sp(units, size)
    }

    /// 字形の並びの送り幅の合計。
    pub fn advance(&self, shaped: &[ShapedGlyph], size: Sp) -> Sp {
        shaped.iter().map(|g| self.to_sp(g, g.advance, size)).sum()
    }

    /// 文字列を整形する。`primary` は主のフォント（[`FaceSel::JA`] か [`FaceSel::LATIN`]）。`solid` は
    /// [`Face::shape`] のとおり。
    ///
    /// 文字列を、字ごとの候補の並び（[`FontSet`] の説明のとおり）が同じ区間に分け、区間ごとに候補の先頭の
    /// フォントで整形する。字形のないクラスタが続く部分は、候補の次のフォントで整形し直す。結合文字・異体字
    /// セレクタなどは、前の字と同じ区間にする。
    pub fn shape(&self, text: &str, flow: Flow, solid: bool, primary: FaceSel) -> Vec<ShapedGlyph> {
        self.shape_with(text, flow, solid, primary, &[])
    }

    /// [`Fonts::shape`] に、OpenType の機能 `features` を当てたもの。
    pub fn shape_with(
        &self,
        text: &str,
        flow: Flow,
        solid: bool,
        primary: FaceSel,
        features: &[crate::FontFeature],
    ) -> Vec<ShapedGlyph> {
        if self.set.overrides.is_empty() && self.set.fallback.is_empty() {
            return self.face(primary).shape(text, flow, solid, primary, features);
        }
        let mut out = Vec::new();
        let (mut seg, mut cur) = (Vec::new(), Vec::new());
        let mut start = 0;
        for (i, c) in text.char_indices() {
            if i > 0 && is_extending(c) {
                continue;
            }
            cur.clear();
            self.candidates(c, primary, &mut cur);
            if i > 0 && cur != seg {
                self.shape_chain(&text[start..i], start, (flow, solid, features), &seg, &mut out);
                start = i;
            }
            std::mem::swap(&mut seg, &mut cur);
        }
        if !text.is_empty() {
            self.shape_chain(&text[start..], start, (flow, solid, features), &seg, &mut out);
        }
        out
    }

    /// `c` の候補のフォントの並び。
    fn candidates(&self, c: char, primary: FaceSel, out: &mut Vec<FaceSel>) {
        let n = self.set.overrides.len();
        let index = |k: usize| FaceSel(u16::try_from(k).expect("フォントが多すぎる"));
        out.extend(self.set.overrides.iter().enumerate().filter(|(_, r)| r.covers(c)).map(|(k, _)| index(2 + k)));
        out.push(primary);
        out.extend(self.set.fallback.iter().enumerate().filter(|(_, r)| r.covers(c)).map(|(k, _)| index(2 + n + k)));
    }

    /// `text`（文字列の全体の `offset` からの部分）を、候補の並び `cands` で整形して `out` に足す。
    fn shape_chain(
        &self,
        text: &str,
        offset: usize,
        (flow, solid, features): (Flow, bool, &[crate::FontFeature]),
        cands: &[FaceSel],
        out: &mut Vec<ShapedGlyph>,
    ) {
        let shift = |gs: &[ShapedGlyph], out: &mut Vec<ShapedGlyph>| {
            out.extend(gs.iter().map(|g| ShapedGlyph { cluster: g.cluster + offset as u32, ..*g }));
        };
        let first = self.face(cands[0]).shape(text, flow, solid, cands[0], features);
        if cands.len() == 1 || first.iter().all(|g| g.gid != 0) {
            shift(&first, out);
            return;
        }
        let missing = |gs: &[ShapedGlyph]| gs.iter().filter(|g| g.gid == 0).count();
        // クラスタ（字形の並びの中で、同じ `cluster` が続く部分）の終わり。字形はクラスタの順に並ぶ。
        let group_end = |k: usize| k + first[k..].iter().take_while(|g| g.cluster == first[k].cluster).count();
        let mut k = 0;
        while k < first.len() {
            let mut end = group_end(k);
            if missing(&first[k..end]) == 0 {
                shift(&first[k..end], out);
                k = end;
                continue;
            }
            while end < first.len() {
                let next = group_end(end);
                if missing(&first[end..next]) == 0 {
                    break;
                }
                end = next;
            }
            let (from, to) = (first[k].cluster as usize, first.get(end).map_or(text.len(), |g| g.cluster as usize));
            let mut sub = Vec::new();
            self.shape_chain(&text[from..to], offset + from, (flow, solid, features), &cands[1..], &mut sub);
            // 次の候補でも字形が減らなければ、前の候補の字形（.notdef）のままにする。
            if missing(&sub) < missing(&first[k..end]) {
                out.extend(sub);
            } else {
                shift(&first[k..end], out);
            }
            k = end;
        }
    }
}

/// 和文・欧文の主のフォントを決めた [`Fonts`]（書体を変えた部分は、その書体のフォントを主にする）。
#[derive(Clone, Copy)]
pub(crate) struct FontView<'a> {
    fonts: &'a Fonts<'a>,
    ja: FaceSel,
    latin: FaceSel,
    /// 整形に当てる OpenType の機能（組んでいる要素の [`crate::InlineStyle::features`]）。
    features: &'a [crate::FontFeature],
}

impl<'a> FontView<'a> {
    /// 主のフォントを `ja`・`latin` にした見え方。
    pub fn with(self, ja: FaceSel, latin: FaceSel) -> FontView<'a> {
        FontView { ja, latin, ..self }
    }

    /// 整形に OpenType の機能 `features` を当てる見え方。
    pub fn with_features(self, features: &'a [crate::FontFeature]) -> FontView<'a> {
        FontView { features, ..self }
    }

    /// [`Fonts::shape`] に、この見え方の OpenType の機能を当てたもの。
    pub fn shape(&self, text: &str, flow: Flow, solid: bool, primary: FaceSel) -> Vec<ShapedGlyph> {
        self.fonts.shape_with(text, flow, solid, primary, self.features)
    }

    pub fn ja_sel(&self) -> FaceSel {
        self.ja
    }

    pub fn latin_sel(&self) -> FaceSel {
        self.latin
    }

    /// 和文の主のフォント（和文の寸法の基準）。
    pub fn ja(&self) -> &'a Face {
        self.fonts.face(self.ja)
    }

    /// 欧文の主のフォント（欧文の寸法の基準）。
    pub fn latin(&self) -> &'a Face {
        self.fonts.face(self.latin)
    }
}

impl<'a> std::ops::Deref for FontView<'a> {
    type Target = Fonts<'a>;

    fn deref(&self) -> &Fonts<'a> {
        self.fonts
    }
}

/// 前の字と同じフォントで組む字（結合文字、異体字セレクタ、ゼロ幅接合子、肌の色の修飾子、タグ文字）。
fn is_extending(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{200C}'..='\u{200D}'
        | '\u{20D0}'..='\u{20FF}'
        | '\u{3099}'..='\u{309A}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FE20}'..='\u{FE2F}'
        | '\u{1F3FB}'..='\u{1F3FF}'
        | '\u{E0020}'..='\u{E007F}'
        | '\u{E0100}'..='\u{E01EF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 試験に使う和文のフォント。環境変数 `WARITSUKE_TEST_JA_FONT` か、TeX Live の原ノ味明朝。
    pub(crate) fn test_ja_font() -> Option<FontData> {
        let path = std::env::var("WARITSUKE_TEST_JA_FONT").unwrap_or_else(|_| {
            "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public/haranoaji/HaranoAjiMincho-Regular.otf".into()
        });
        std::fs::read(path).ok().map(FontData::new)
    }

    #[test]
    fn shapes_vertically() {
        let Some(data) = test_ja_font() else { return };
        let face = Face::load(&data).unwrap();
        let h = face.shape("「あ」", Flow::Horizontal, true, FaceSel::JA, &[]);
        let v = face.shape("「あ」", Flow::Vertical, true, FaceSel::JA, &[]);
        assert_eq!(h.len(), 3);
        assert_eq!(v.len(), 3);
        // 縦書きでは「」が縦書き用の字形に置き換わる。
        assert_ne!(h[0].gid, v[0].gid);
        assert_eq!(h[1].gid, v[1].gid);
        assert!(v.iter().all(|g| g.advance == 1000), "{v:?}");
        assert_eq!(v[2].cluster, "「あ".len() as u32);
    }
}
