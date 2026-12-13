//! 表示リストを SVG に描く。組版の結果を目で確かめるための道具（ライブラリの一部ではない）。
//!
//! 字形は輪郭（パス）にして描くので、SVG を見る側にフォントは要らない。

use std::collections::HashMap;
use std::fmt::Write;

use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, SvgSink};
use read_fonts::types::GlyphId;
use waritsuke_core::{DisplayItem, FontId, Layout, Page, PageSide, Region, Rotation, Sp};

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
    page_svg_with(layout, page, outlines, &|key| key.to_string())
}

/// [`page_svg`] と同じで、外部オブジェクトの画像の参照を `href`（鍵から参照へ）で決める。原稿と別のフォルダに
/// 書き出すとき、相対パスの鍵を書き出し先から見たパスに直すのに使う。
pub fn page_svg_with(layout: &Layout, page: &Page, outlines: &mut Outlines, href: &dyn Fn(&str) -> String) -> String {
    page_svg_special(layout, page, outlines, href, &|_| None)
}

/// [`page_svg_with`] と同じで、構造の節（[`Layout::specials`]）の中身の SVG を、節の断片の矩形にそのまま描く
/// （本文の上）。`content` は節から中身の SVG（`<svg viewBox="…">…</svg>` など、そのまま入れられる SVG の断片）を
/// 引く。`None` の節は描かない。断片は入れ子の `svg` の枠（矩形の大きさ）に入るので、中身の `svg` に幅と高さを
/// 書かなければ枠いっぱいに伸びる。
pub fn page_svg_special(
    layout: &Layout,
    page: &Page,
    outlines: &mut Outlines,
    href: &dyn Fn(&str) -> String,
    content: &dyn Fn(&waritsuke_core::SpecialItem) -> Option<String>,
) -> String {
    let (w, h) = (pt(page.width), pt(page.height));
    let mut s = String::new();
    writeln!(s, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}pt" height="{h}pt" viewBox="0 0 {w} {h}">"#)
        .unwrap();
    // 紙（地の色があれば塗る）。
    let paper = paint_attr(layout, "fill", page.color, Some("white"));
    writeln!(s, r#"<rect width="{w}" height="{h}"{paper} stroke="gray" stroke-width="0.5"/>"#).unwrap();
    for item in page.primitives() {
        if let DisplayItem::Rule(rule) = item {
            let r = rule.rect;
            let (x, y, rw, rh) = (pt(r.x), pt(r.y), pt(r.width), pt(r.height));
            let fill = paint_attr(layout, "fill", rule.fill, None);
            writeln!(s, r#"<rect x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}"{fill}/>"#).unwrap();
            continue;
        }
        if let DisplayItem::Line(l) = item {
            writeln!(
                s,
                r#"<line x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}"{} stroke-width="{:.3}"/>"#,
                pt(l.from.0),
                pt(l.from.1),
                pt(l.to.0),
                pt(l.to.1),
                paint_attr(layout, "stroke", l.stroke, Some("black")),
                pt(l.thickness)
            )
            .unwrap();
            continue;
        }
        if let DisplayItem::Wave(w) = item {
            let points: Vec<String> =
                w.centerline().iter().map(|&(x, y)| format!("{:.3},{:.3}", pt(x), pt(y))).collect();
            writeln!(
                s,
                r#"<polyline points="{}" fill="none"{} stroke-width="{:.3}"/>"#,
                points.join(" "),
                paint_attr(layout, "stroke", w.stroke, Some("black")),
                pt(w.thickness)
            )
            .unwrap();
            continue;
        }
        if let DisplayItem::Object(o) = item {
            // 外部オブジェクト：鍵を画像の参照にし、箱の枠を破線で描く（画像がなくても場所が分かるように）。
            let (x, y, rw, rh) = (pt(o.rect.x), pt(o.rect.y), pt(o.rect.width), pt(o.rect.height));
            let (key, alt) = (escape(&href(&o.key)), escape(&o.alt));
            let image = |x: f64, y: f64| {
                format!(
                    r#"<image x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}" href="{key}" preserveAspectRatio="xMidYMid meet"><title>{alt}</title></image>"#
                )
            };
            match o.clip {
                // 途中で断つもの：入れ子の svg の枠で切る。
                Some(c) => {
                    let (cx, cy) = (pt(c.x), pt(c.y));
                    writeln!(
                        s,
                        r#"<svg x="{cx:.3}" y="{cy:.3}" width="{:.3}" height="{:.3}" overflow="hidden">{}</svg>"#,
                        pt(c.width),
                        pt(c.height),
                        image(x - cx, y - cy)
                    )
                    .unwrap();
                }
                None => writeln!(s, "{}", image(x, y)).unwrap(),
            }
            writeln!(
                s,
                r#"<rect x="{x:.3}" y="{y:.3}" width="{rw:.3}" height="{rh:.3}" fill="none" stroke="gray" stroke-width="0.3" stroke-dasharray="2 1"/>"#
            )
            .unwrap();
            continue;
        }
        let DisplayItem::Glyphs(run) = item else { continue };
        // 字の塗りと輪郭の線は、並びごとに一つの `g` に付ける（線の太さは字形の座標系に掛かる前の pt）。
        let fill = paint_attr(layout, "fill", run.fill, None);
        let stroke = run.stroke.map_or(String::new(), |(p, w)| {
            format!(
                r#"{} stroke-width="{:.3}" vector-effect="non-scaling-stroke""#,
                paint_attr(layout, "stroke", Some(p), None),
                pt(w)
            )
        });
        // 色のない並び（既定の黒）は、これまでどおり `g` で包まない。
        let group = !fill.is_empty() || !stroke.is_empty();
        if group {
            writeln!(s, "<g{fill}{stroke}>").unwrap();
        }
        for g in &run.glyphs {
            let (path, upem) = outlines.path(layout, run.font, g.id);
            if path.is_empty() {
                continue;
            }
            let k = pt(run.size) / f64::from(upem);
            // フォントの座標は上向きが正。時計回りの 90° 回転では、字形の右が下、上が右になる。
            // 倍率は字形自身の x・y 方向にかける。
            let sx = f64::from(run.x_scale.0) / 65536.0;
            let sy = f64::from(run.y_scale.0) / 65536.0;
            let (a, b, c, d) = match run.rotation {
                Rotation::Upright => (k * sx, 0.0, 0.0, -k * sy),
                Rotation::Clockwise90 => (0.0, k * sx, k * sy, 0.0),
            };
            let (e, f) = (pt(g.x), pt(g.y));
            writeln!(s, r#"<path transform="matrix({a:.6} {b:.6} {c:.6} {d:.6} {e:.3} {f:.3})" d="{path}"/>"#).unwrap();
        }
        if group {
            s.push_str("</g>\n");
        }
    }
    let index = layout.pages.iter().position(|p| std::ptr::eq(p, page)).map(|i| i as u32);
    for special in &layout.specials {
        let frags: Vec<_> = special.fragments.iter().filter(|f| Some(f.0) == index).map(|f| f.1).collect();
        if frags.is_empty() {
            continue;
        }
        let Some(svg) = content(special) else { continue };
        for r in frags {
            writeln!(
                s,
                r#"<svg x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" overflow="visible">{svg}</svg>"#,
                pt(r.x),
                pt(r.y),
                pt(r.width),
                pt(r.height)
            )
            .unwrap();
        }
    }
    s.push_str("</svg>\n");
    s
}

/// 塗り・線の属性（外典の sRGB と不透明度）。`None` なら `default` の色（`None` なら属性を書かない。SVG の既定の
/// 塗りは黒）。
fn paint_attr(layout: &Layout, attr: &str, paint: Option<waritsuke_core::Paint>, default: Option<&str>) -> String {
    let Some(p) = paint else {
        return default.map_or(String::new(), |c| format!(r#" {attr}="{c}""#));
    };
    let byte = |v: i32| i64::from(v).clamp(0, 65536) * 255 / 65536;
    let [r, g, b] = layout.colors.get(p.color.0 as usize).map_or([0; 3], |c| c.apocrypha.srgb.map(|v| v.0));
    let mut out = format!(r##" {attr}="#{:02x}{:02x}{:02x}""##, byte(r), byte(g), byte(b));
    if p.alpha.0 < 65536 {
        write!(out, r#" {attr}-opacity="{:.4}""#, f64::from(p.alpha.0.max(0)) / 65536.0).unwrap();
    }
    out
}

/// XML の属性値・文字データの特殊文字を参照にする。
/// ページの領域（公開情報、[`Page::regions`]）の確認用の図。`pages` を見開きに並べ（左ページを左に）、領域ごとに
/// 枠と、`\overlay` の書き方での名前と、mm の座標（左上と大きさ）を描く。
pub fn regions_svg(pages: &[&Page]) -> String {
    let mut pages: Vec<&Page> = pages.to_vec();
    pages.sort_by_key(|p| p.place.map(|pl| pl.side != PageSide::Left));
    let gap = 20.0;
    let width: f64 = pages.iter().map(|p| pt(p.width)).sum::<f64>() + gap * (pages.len().max(1) - 1) as f64;
    let height = pages.iter().map(|p| pt(p.height)).fold(0.0, f64::max);
    let mut s = String::new();
    writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}pt" height="{height}pt" viewBox="0 0 {width} {height}" font-family="sans-serif">"#
    )
    .unwrap();
    let mm = |v: Sp| pt(v) * 25.4 / 72.27;
    let mut left = 0.0;
    for page in pages {
        writeln!(s, r#"<g transform="translate({left} 0)">"#).unwrap();
        writeln!(
            s,
            r#"<rect width="{}" height="{}" fill="white" stroke="gray" stroke-width="0.5"/>"#,
            pt(page.width),
            pt(page.height)
        )
        .unwrap();
        for (k, (region, r)) in page.regions.iter().enumerate() {
            let name = match region {
                Region::Paper => "paper".to_string(),
                Region::TextBlock => "textblock".to_string(),
                Region::Column(n) => format!("column{}", n + 1),
                Region::Folio(n) => format!("folio{}", n + 1),
                Region::Notes(n) => format!("notes{}", n + 1),
                Region::Parallel(k) => format!("{k:?}").to_lowercase() + "s",
                Region::Named(n) => n.clone(),
                _ => format!("{region:?}"),
            };
            let color = ["#888", "#d33", "#36c", "#393", "#c6c"][k % 5];
            let (x, y, w, h) = (pt(r.x), pt(r.y), pt(r.width), pt(r.height));
            writeln!(s, r#"<rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}" fill="none" stroke="{color}" stroke-width="0.6"/>"#).unwrap();
            let label = format!("{name}  ({:.1}, {:.1}) {:.1}×{:.1} mm", mm(r.x), mm(r.y), mm(r.width), mm(r.height));
            // 名前は枠の左上の内側（紙は下の外にはみ出さないよう、行をずらす）。
            writeln!(
                s,
                r#"<text x="{:.3}" y="{:.3}" font-size="5" fill="{color}">{}</text>"#,
                x + 1.5,
                y + 6.0 + 6.0 * (k % 2) as f64,
                escape(&label)
            )
            .unwrap();
        }
        if let Some(place) = page.place {
            let side = if place.side == PageSide::Left { "left" } else { "right" };
            writeln!(
                s,
                r##"<text x="2" y="{:.3}" font-size="6" fill="#444">p. {} ({side})</text>"##,
                pt(page.height) - 3.0,
                place.number
            )
            .unwrap();
        }
        writeln!(s, "</g>").unwrap();
        left += pt(page.width) + gap;
    }
    s.push_str("</svg>\n");
    s
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
