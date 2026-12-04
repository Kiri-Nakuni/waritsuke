//! 表示リストを SVG に描く。組版の結果を目で確かめるための道具（ライブラリの一部ではない）。
//!
//! 字形は輪郭（パス）にして描くので、SVG を見る側にフォントは要らない。

use std::collections::HashMap;
use std::fmt::Write;

use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, SvgSink};
use read_fonts::types::GlyphId;
use waritsuke_core::{DisplayItem, FontId, Layout, Page, Rotation};

/// 字形の輪郭のキャッシュ。
#[derive(Default)]
pub struct Outlines {
    fonts: HashMap<FontId, (read_fonts::model::Font, u16)>,
    paths: HashMap<(FontId, u32), String>,
}

impl Outlines {
    fn path(&mut self, layout: &Layout, font: FontId, gid: u32) -> (&str, u16) {
        let (f, upem) = self.fonts.entry(font).or_insert_with(|| {
            let data = layout.font(font).expect("表示リストのフォント");
            let f = read_fonts::model::Font::new(data.bytes().to_vec(), data.index()).expect("フォント");
            let upem = f.units_per_em();
            (f, upem)
        });
        let upem = *upem;
        let path = self.paths.entry((font, gid)).or_insert_with(|| {
            let mut sink = SvgSink::new();
            if let Some(g) = f.outline_glyphs().get(GlyphId::new(gid)) {
                let _ = g.draw(&DrawOptions::new(), DrawMemory::default(), &mut sink);
            }
            sink.to_string()
        });
        (path, upem)
    }
}

fn pt(sp: waritsuke_core::Sp) -> f64 {
    sp.0 as f64 / 65536.0
}

/// ページを SVG にする。単位は pt。
pub fn page_svg(layout: &Layout, page: &Page, outlines: &mut Outlines) -> String {
    let (w, h) = (pt(page.width), pt(page.height));
    let mut s = String::new();
    writeln!(s, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}pt" height="{h}pt" viewBox="0 0 {w} {h}">"#)
        .unwrap();
    writeln!(s, r#"<rect width="{w}" height="{h}" fill="white" stroke="gray" stroke-width="0.5"/>"#).unwrap();
    for item in page.all_items() {
        if let DisplayItem::Rule(r) = item {
            let (x, y, rw, rh) = (pt(r.x), pt(r.y), pt(r.width), pt(r.height));
            writeln!(s, r#"<rect x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}"/>"#).unwrap();
            continue;
        }
        if let DisplayItem::Object(o) = item {
            // 外部オブジェクト：鍵を画像の参照にし、箱の枠を破線で描く（画像がなくても場所が分かるように）。
            let (x, y, rw, rh) = (pt(o.rect.x), pt(o.rect.y), pt(o.rect.width), pt(o.rect.height));
            let (key, alt) = (escape(&o.key), escape(&o.alt));
            writeln!(
                s,
                r#"<image x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}" href="{key}" preserveAspectRatio="xMidYMid meet"><title>{alt}</title></image>"#
            )
            .unwrap();
            writeln!(
                s,
                r#"<rect x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}" fill="none" stroke="gray" stroke-width="0.3" stroke-dasharray="2 1"/>"#
            )
            .unwrap();
            continue;
        }
        let DisplayItem::Glyphs(run) = item else { continue };
        for g in &run.glyphs {
            let (path, upem) = outlines.path(layout, run.font, g.id);
            if path.is_empty() {
                continue;
            }
            let k = pt(run.size) / f64::from(upem);
            // フォントの座標は上向きが正。時計回りの 90° 回転では、字形の右が下、上が右になる。
            // 横の倍率は字形自身の x 方向にかける。
            let sx = f64::from(run.x_scale.0) / 65536.0;
            let (a, b, c, d) = match run.rotation {
                Rotation::Upright => (k * sx, 0.0, 0.0, -k),
                Rotation::Clockwise90 => (0.0, k * sx, k, 0.0),
            };
            let (e, f) = (pt(g.x), pt(g.y));
            writeln!(s, r#"<path transform="matrix({a:.6} {b:.6} {c:.6} {d:.6} {e:.3} {f:.3})" d="{path}"/>"#).unwrap();
        }
    }
    s.push_str("</svg>\n");
    s
}

/// XML の属性値・文字データの特殊文字を参照にする。
fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
