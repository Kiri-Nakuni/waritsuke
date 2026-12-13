//! C++ の描画関数との橋渡しと、表示リストから描画の列を作る処理。
//!
//! フォントの切り替えは稀（文書ごとに数種類）と仮定し、同じフォント・大きさ・向きの字形の並び（run）を
//! 一つの `QGlyphRun` で描く。`QRawFont` はフォントと大きさの組ごとに C++ の側でキャッシュする。

use std::path::Path;

use waritsuke_core::{ColorEntry, DisplayItem, Layout, Page, Paint, Region, Rotation, Sp};

// cxx が生成する関数には、上の `# Safety` の説明が付かない。
#[allow(clippy::missing_safety_doc)]
#[cxx::bridge(namespace = "waritsuke")]
pub mod ffi {
    /// 同じフォント・大きさ・向きの字形の並び。字形は `glyphs[start..start + len]`。大きさは px。
    struct PaintRun {
        font: u64,
        size: f64,
        rotated: bool,
        /// 字形の横・縦（字形自身の x・y 方向）の倍率。
        x_scale: f64,
        y_scale: f64,
        start: usize,
        len: usize,
        /// 字の塗りの色（0xAARRGGBB）。
        fill: u32,
        /// 字の輪郭の線の色（0xAARRGGBB）と太さ（px）。太さが 0 なら引かない。
        stroke: u32,
        stroke_width: f64,
    }

    /// 字形一つ。位置はページの中の px（字形の原点）。
    struct PaintGlyph {
        id: u32,
        x: f64,
        y: f64,
    }

    /// 外部オブジェクト一つ。矩形は px、`path` は画像のファイルのパス（読めなければ枠だけを描く）。
    struct PaintObject {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        path: String,
        /// 描く範囲を限る矩形（px）。`clip_width` が負なら限らない。
        clip_x: f64,
        clip_y: f64,
        clip_width: f64,
        clip_height: f64,
    }

    /// 構造の節の中身の SVG 一つ。矩形は px で、SVG の全体をこの矩形に伸ばして描く。
    struct PaintSvg {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        svg: String,
    }

    /// ページの領域一つ（確認用の表示）。矩形は px。
    struct PaintRegion {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        label: String,
    }

    unsafe extern "C++" {
        include!("waritsuke-qt/cpp/paint.h");
        include!(<QtGui/QPainter>);
        #[namespace = ""]
        type QPainter = cxx_qt_lib::QPainter;

        /// フォントを登録する（単体のフォントのバイト列）。同じ `key` の二度目は何もしない。
        fn register_font(key: u64, data: &[u8]);

        /// 字形の並びを描く。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_runs(painter: *mut QPainter, runs: &[PaintRun], glyphs: &[PaintGlyph]);

        /// ページの紙（白い矩形）と地の色（0xAARRGGBB）を描く。座標は px。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_paper(painter: *mut QPainter, x: f64, y: f64, width: f64, height: f64, color: u32);

        /// 罫（塗りつぶした矩形）を描く。`rects` は px の x, y, 幅, 高さ, 色（0xAARRGGBB）を続けた列。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_rules(painter: *mut QPainter, rects: &[f64]);

        /// 波線を描く。`lines` は線ごとに、色（0xAARRGGBB）、太さ、点の数 n、px の点 x, y を n 個、を続けた列。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_waves(painter: *mut QPainter, lines: &[f64]);

        /// 選んだ字形を示す色の矩形を描く。`rects` は px の x, y, 幅, 高さ を続けた列。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_selection(painter: *mut QPainter, rects: &[f64]);

        /// 外部オブジェクトを描く：画像を縦横比を保って矩形に収める。`frames` なら矩形の枠を破線で描く（確認用）。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_objects(painter: *mut QPainter, objects: &[PaintObject], frames: bool);

        /// 構造の節の中身の SVG を、それぞれの矩形に描く（読めない SVG は飛ばす）。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_svgs(painter: *mut QPainter, svgs: &[PaintSvg]);

        /// ページの領域の枠と名前を描く（確認用）。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_regions(painter: *mut QPainter, regions: &[PaintRegion]);

        /// クリップボードに文字列を入れる。
        fn set_clipboard_text(text: &str);

        /// 確認用：ページを白地の画像に描き、PNG に保存する。
        fn save_png(
            path: &str,
            width: i32,
            height: i32,
            runs: &[PaintRun],
            glyphs: &[PaintGlyph],
            rules: &[f64],
        ) -> bool;
    }
}

pub use ffi::{PaintGlyph, PaintObject, PaintRegion, PaintRun, PaintSvg};

/// 組版の結果のフォントを、描画の側に登録する（フォントの集合は単体のフォントにしてから）。
pub fn register_fonts(layout: &Layout) {
    for f in &layout.fonts {
        if let Some(bytes) = crate::sfnt::single_face(f.bytes(), f.index()) {
            ffi::register_font(f.id().value() as u64, &bytes);
        }
    }
}

/// 塗り・線の色を 0xAARRGGBB にする（外典の sRGB と不透明度。`None` は不透明の黒）。
pub fn argb(colors: &[ColorEntry], paint: Option<Paint>) -> u32 {
    let Some(p) = paint else { return 0xff00_0000 };
    let byte = |v: i32| (i64::from(v).clamp(0, 65536) * 255 / 65536) as u32;
    let [r, g, b] = colors.get(p.color.0 as usize).map_or([0; 3], |c| c.apocrypha.srgb.map(|v| v.0));
    (byte(p.alpha.0) << 24) | (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// ページの罫を、`scale`（px / pt）で px の x, y, 幅, 高さ, 色 の列にする。
pub fn page_rules(page: &Page, colors: &[ColorEntry], scale: f64) -> Vec<f64> {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    page.primitives()
        .filter_map(|item| match item {
            DisplayItem::Rule(r) => {
                Some([px(r.rect.x), px(r.rect.y), px(r.rect.width), px(r.rect.height), f64::from(argb(colors, r.fill))])
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// ページの波線と線分（二点の折れ線）を、`scale`（px / pt）で [`ffi::paint_waves`] の列にする。`(dx, dy)` だけ
/// 動かす。
pub fn page_waves(page: &Page, colors: &[ColorEntry], scale: f64, (dx, dy): (f64, f64)) -> Vec<f64> {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let mut out = Vec::new();
    for item in page.primitives() {
        if let DisplayItem::Wave(w) = item {
            let points = w.centerline();
            out.extend([f64::from(argb(colors, w.stroke)), px(w.thickness), points.len() as f64]);
            out.extend(points.iter().flat_map(|&(x, y)| [px(x) + dx, px(y) + dy]));
        }
        if let DisplayItem::Line(l) = item {
            out.extend([f64::from(argb(colors, l.stroke)), px(l.thickness), 2.0]);
            out.extend([l.from, l.to].iter().flat_map(|&(x, y)| [px(x) + dx, px(y) + dy]));
        }
    }
    out
}

/// ページの表示リストを、`scale`（px / pt）で描画の列にする。隣り合う同じ組の並びはまとめる。
pub fn page_runs(page: &Page, colors: &[ColorEntry], scale: f64) -> (Vec<PaintRun>, Vec<PaintGlyph>) {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let mut runs: Vec<PaintRun> = Vec::new();
    let mut glyphs = Vec::new();
    for item in page.primitives() {
        let DisplayItem::Glyphs(run) = item else { continue };
        let (font, size, rotated) = (run.font.value() as u64, px(run.size), run.rotation == Rotation::Clockwise90);
        let x_scale = f64::from(run.x_scale.0) / 65536.0;
        let y_scale = f64::from(run.y_scale.0) / 65536.0;
        let fill = argb(colors, run.fill);
        let (stroke, stroke_width) = run.stroke.map_or((0, 0.0), |(p, w)| (argb(colors, Some(p)), px(w)));
        match runs.last_mut() {
            Some(r)
                if r.font == font
                    && r.size == size
                    && r.rotated == rotated
                    && r.x_scale == x_scale
                    && r.y_scale == y_scale
                    && r.fill == fill
                    && r.stroke == stroke
                    && r.stroke_width == stroke_width =>
            {
                r.len += run.glyphs.len()
            }
            _ => runs.push(PaintRun {
                font,
                size,
                rotated,
                x_scale,
                y_scale,
                start: glyphs.len(),
                len: run.glyphs.len(),
                fill,
                stroke,
                stroke_width,
            }),
        }
        glyphs.extend(run.glyphs.iter().map(|g| PaintGlyph { id: g.id, x: px(g.x), y: px(g.y) }));
    }
    (runs, glyphs)
}

/// ページの外部オブジェクトを、`scale`（px / pt）で、本文の下に描くもの（深さが負）と、本文と上に描くものに
/// 分ける（それぞれ深さの順）。相対パスの鍵は `base` からのパスにする。
pub fn page_objects(page: &Page, scale: f64, base: &Path) -> (Vec<PaintObject>, Vec<PaintObject>) {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let (mut under, mut over) = (Vec::new(), Vec::new());
    for item in page.primitives() {
        let DisplayItem::Object(o) = item else { continue };
        let path = base.join(&o.key).to_string_lossy().into_owned();
        let clip = o.clip.map_or((0.0, 0.0, -1.0, -1.0), |c| (px(c.x), px(c.y), px(c.width), px(c.height)));
        let p = PaintObject {
            x: px(o.rect.x),
            y: px(o.rect.y),
            width: px(o.rect.width),
            height: px(o.rect.height),
            path,
            clip_x: clip.0,
            clip_y: clip.1,
            clip_width: clip.2,
            clip_height: clip.3,
        };
        if o.depth < 0 { under.push(p) } else { over.push(p) }
    }
    (under, over)
}

/// ページの領域を、`scale`（px / pt）で、`\\overlay` での名前と mm の座標の付いた矩形にする。
pub fn page_regions(page: &Page, scale: f64) -> Vec<PaintRegion> {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let mm = |sp: Sp| sp.0 as f64 / 65536.0 * 25.4 / 72.27;
    page.regions
        .iter()
        .map(|(region, r)| {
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
            let label = format!("{name}  ({:.1}, {:.1}) {:.1}×{:.1} mm", mm(r.x), mm(r.y), mm(r.width), mm(r.height));
            PaintRegion { x: px(r.x), y: px(r.y), width: px(r.width), height: px(r.height), label }
        })
        .collect()
}

/// ページ `page`（[`Layout::pages`] の番号）の構造の節の断片を、`scale`（px / pt）で、中身の SVG を描く矩形にする。
/// `content` は節から中身の SVG を引く（`None` の節は描かない）。
pub fn page_specials(
    layout: &Layout,
    page: usize,
    scale: f64,
    content: &dyn Fn(&waritsuke_core::SpecialItem) -> Option<String>,
) -> Vec<PaintSvg> {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let mut out = Vec::new();
    for special in &layout.specials {
        let mut frags = special.fragments.iter().filter(|f| f.0 as usize == page).peekable();
        if frags.peek().is_none() {
            continue;
        }
        let Some(svg) = content(special) else { continue };
        out.extend(frags.map(|&(_, r)| PaintSvg {
            x: px(r.x),
            y: px(r.y),
            width: px(r.width),
            height: px(r.height),
            svg: svg.clone(),
        }));
    }
    out
}
