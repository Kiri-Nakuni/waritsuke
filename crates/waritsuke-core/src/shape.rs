//! フォントの読み込みと整形。
//!
//! 整形は harfrust（HarfBuzz の Rust 版）で行う。値はフォントの単位のまま返し、sp への換算は
//! [`Face::to_sp`] の一か所で行う。

use crate::font::FontData;
use crate::length::{Sp, xn_over_d};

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

/// 整形した字形一つ。値はフォントの単位。
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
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
    pub fn shape(&self, text: &str, flow: Flow, solid: bool) -> Vec<ShapedGlyph> {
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
        let options = harfrust::ShapeOptions::new().features(&features);
        harfrust::shape(&shaper, &mut buf, options).expect("整形に失敗した");
        buf.glyph_infos()
            .iter()
            .zip(buf.glyph_positions())
            .map(|(i, p)| ShapedGlyph {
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
        let h = face.shape("「あ」", Flow::Horizontal, true);
        let v = face.shape("「あ」", Flow::Vertical, true);
        assert_eq!(h.len(), 3);
        assert_eq!(v.len(), 3);
        // 縦書きでは「」が縦書き用の字形に置き換わる。
        assert_ne!(h[0].gid, v[0].gid);
        assert_eq!(h[1].gid, v[1].gid);
        assert!(v.iter().all(|g| g.advance == 1000), "{v:?}");
        assert_eq!(v[2].cluster, "「あ".len() as u32);
    }
}
