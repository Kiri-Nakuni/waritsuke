//! C++ の描画関数との橋渡しと、表示リストから描画の列を作る処理。
//!
//! フォントの切り替えは稀（文書ごとに数種類）と仮定し、同じフォント・大きさ・向きの字形の並び（run）を
//! 一つの `QGlyphRun` で描く。`QRawFont` はフォントと大きさの組ごとに C++ の側でキャッシュする。

use waritsuke_core::{DisplayItem, Layout, Page, Rotation, Sp};

// cxx が生成する関数には、上の `# Safety` の説明が付かない。
#[allow(clippy::missing_safety_doc)]
#[cxx::bridge(namespace = "waritsuke")]
pub mod ffi {
    /// 同じフォント・大きさ・向きの字形の並び。字形は `glyphs[start..start + len]`。大きさは px。
    struct PaintRun {
        font: u64,
        size: f64,
        rotated: bool,
        /// 字形の横（字形自身の x 方向）の倍率。
        x_scale: f64,
        start: usize,
        len: usize,
    }

    /// 字形一つ。位置はページの中の px（字形の原点）。
    struct PaintGlyph {
        id: u32,
        x: f64,
        y: f64,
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

        /// ページの地（白い矩形）を描く。座標は px。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_paper(painter: *mut QPainter, x: f64, y: f64, width: f64, height: f64);

        /// 罫（黒く塗りつぶした矩形）を描く。`rects` は px の x, y, 幅, 高さ を続けた列。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_rules(painter: *mut QPainter, rects: &[f64]);

        /// 選んだ字形を示す色の矩形を描く。`rects` は px の x, y, 幅, 高さ を続けた列。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_selection(painter: *mut QPainter, rects: &[f64]);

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

pub use ffi::{PaintGlyph, PaintRun};

/// 組版の結果のフォントを、描画の側に登録する（フォントの集合は単体のフォントにしてから）。
pub fn register_fonts(layout: &Layout) {
    for f in &layout.fonts {
        if let Some(bytes) = crate::sfnt::single_face(f.bytes(), f.index()) {
            ffi::register_font(f.id().value() as u64, &bytes);
        }
    }
}

/// ページの罫を、`scale`（px / pt）で px の x, y, 幅, 高さ の列にする。
pub fn page_rules(page: &Page, scale: f64) -> Vec<f64> {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    page.items
        .iter()
        .filter_map(|item| match item {
            DisplayItem::Rule(r) => Some([px(r.x), px(r.y), px(r.width), px(r.height)]),
            _ => None,
        })
        .flatten()
        .collect()
}

/// ページの表示リストを、`scale`（px / pt）で描画の列にする。隣り合う同じ組の並びはまとめる。
pub fn page_runs(page: &Page, scale: f64) -> (Vec<PaintRun>, Vec<PaintGlyph>) {
    let px = |sp: Sp| sp.0 as f64 / 65536.0 * scale;
    let mut runs: Vec<PaintRun> = Vec::new();
    let mut glyphs = Vec::new();
    for item in &page.items {
        let DisplayItem::Glyphs(run) = item else { continue };
        let (font, size, rotated) = (run.font.value() as u64, px(run.size), run.rotation == Rotation::Clockwise90);
        let x_scale = f64::from(run.x_scale.0) / 65536.0;
        match runs.last_mut() {
            Some(r) if r.font == font && r.size == size && r.rotated == rotated && r.x_scale == x_scale => {
                r.len += run.glyphs.len()
            }
            _ => runs.push(PaintRun { font, size, rotated, x_scale, start: glyphs.len(), len: run.glyphs.len() }),
        }
        glyphs.extend(run.glyphs.iter().map(|g| PaintGlyph { id: g.id, x: px(g.x), y: px(g.y) }));
    }
    (runs, glyphs)
}
