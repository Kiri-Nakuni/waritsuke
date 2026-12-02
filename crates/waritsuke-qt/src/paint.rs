//! C++ の描画関数との橋渡し。

#[cxx::bridge(namespace = "waritsuke")]
pub mod ffi {
    /// 描く字形一つ。座標と大きさは px。
    struct PaintGlyph {
        font: u64,
        size: f64,
        rotated: bool,
        id: u32,
        x: f64,
        y: f64,
    }

    unsafe extern "C++" {
        include!("waritsuke-qt/cpp/paint.h");
        include!(<QtGui/QPainter>);
        #[namespace = ""]
        type QPainter = cxx_qt_lib::QPainter;

        fn register_font(key: u64, data: &[u8]);
        /// 字形の列を描く。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        unsafe fn paint_glyphs(painter: *mut QPainter, glyphs: &[PaintGlyph]);
    }
}
