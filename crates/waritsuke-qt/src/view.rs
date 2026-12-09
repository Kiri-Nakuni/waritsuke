//! QML の項目 `TypesetView`：テスト用の記法の原稿（ファイルか文字列）を別のスレッドで組み、一ページを描く。

use std::pin::Pin;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QRect, QString};

use crate::paint::ffi::{paint_selection, set_clipboard_text};
use crate::paint::register_fonts;
use crate::preview::{
    Preview, ScaleMode, Source, View, glyph_at, page_paint, placement, selected_text, selection_rects,
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qrect.h");
        type QRect = cxx_qt_lib::QRect;
        include!(<QtGui/QPainter>);
        type QPainter = cxx_qt_lib::QPainter;
    }

    unsafe extern "C++Qt" {
        include!(<QtQuick/QQuickPaintedItem>);
        #[qobject]
        type QQuickPaintedItem;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// テスト用の記法の原稿を組み、`page` 番目（0 始まり）のページを描く。
        ///
        /// - 原稿：`text` が空でなければ `text`（フォントのパスは `baseDir` から）、空なら `file`。
        /// - `text` の変更は、`debounceMs` の間に次の変更がなければ組む。`file` の変更はすぐ組む。
        /// - 倍率：`scaleMode` が `"width"`（項目の幅に合わせる）・`"page"`（ページの全体を収める）・
        ///   `"fixed"`（`zoom` px / pt）。`contentWidth`・`contentHeight` は、その倍率でのページの大きさ（px）。
        #[qobject]
        #[qml_element]
        #[base = QQuickPaintedItem]
        #[qproperty(QString, file)]
        #[qproperty(QString, text)]
        #[qproperty(QString, base_dir)]
        #[qproperty(i32, debounce_ms)]
        #[qproperty(i32, page)]
        #[qproperty(i32, page_count)]
        #[qproperty(i32, focus_block)]
        #[qproperty(QString, status)]
        #[qproperty(QString, scale_mode)]
        #[qproperty(f64, zoom)]
        #[qproperty(bool, show_regions)]
        #[qproperty(f64, content_width)]
        #[qproperty(f64, content_height)]
        #[qproperty(i32, selection_start)]
        #[qproperty(i32, selection_end)]
        type TypesetView = super::TypesetViewRust;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// 原稿を読み直して組み直す（待たずに）。
        #[qinvokable]
        fn reload(self: Pin<&mut TypesetView>);

        /// 項目の中の位置（px）に最も近い本文の字の番号（ページの中の読む順）。字がなければ -1。
        /// `selectionStart`・`selectionEnd` に入れると、その間（両端を含む）の字を選んだ色で描く（-1 で選ばない）。
        #[qinvokable]
        fn glyph_at(self: &TypesetView, x: f64, y: f64) -> i32;

        /// 今のページのノンブルの文字列（ページの数とは別に数える）。ノンブルがなければ空。
        #[qinvokable]
        fn page_label(self: &TypesetView) -> QString;

        /// 今のページの見開きの左右：`"left"`・`"right"`。ページなしのモードでは空。
        #[qinvokable]
        fn page_side(self: &TypesetView) -> QString;

        /// 今のページの本文の字の数。
        #[qinvokable]
        fn text_glyph_count(self: &TypesetView) -> i32;

        /// 選んだ字の文字列（ルビ・圏点・行末のハイフンを除く。段落の区切りと強制改行は改行、欧文の語の間は
        /// 空白）。選んでいなければ空。
        #[qinvokable]
        fn selected_text(self: &TypesetView) -> QString;

        /// 選んだ字の文字列をクリップボードに入れる。
        #[qinvokable]
        fn copy_selection(self: &TypesetView);

        #[cxx_override]
        unsafe fn paint(self: Pin<&mut TypesetView>, painter: *mut QPainter);

        #[inherit]
        fn update(self: Pin<&mut TypesetView>, rect: &QRect);

        #[inherit]
        fn width(self: &TypesetView) -> f64;

        #[inherit]
        fn height(self: &TypesetView) -> f64;
    }

    impl cxx_qt::Threading for TypesetView {}
    impl cxx_qt::Initialize for TypesetView {}
}

/// `TypesetView` の Rust の側の状態。
pub struct TypesetViewRust {
    file: QString,
    text: QString,
    base_dir: QString,
    debounce_ms: i32,
    page: i32,
    page_count: i32,
    focus_block: i32,
    status: QString,
    scale_mode: QString,
    zoom: f64,
    show_regions: bool,
    content_width: f64,
    content_height: f64,
    selection_start: i32,
    selection_end: i32,
    preview: Preview,
}

impl Default for TypesetViewRust {
    fn default() -> Self {
        TypesetViewRust {
            file: QString::default(),
            text: QString::default(),
            base_dir: QString::default(),
            debounce_ms: 300,
            page: 0,
            page_count: 0,
            focus_block: -1,
            status: QString::default(),
            scale_mode: QString::from("width"),
            zoom: 1.0,
            show_regions: false,
            content_width: 0.0,
            content_height: 0.0,
            selection_start: -1,
            selection_end: -1,
            preview: Preview::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::TypesetView {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_file_changed(|view| view.reload()).release();
        self.as_mut().on_text_changed(|view| view.request(true)).release();
        self.as_mut().on_focus_block_changed(|view| view.request(true)).release();
        self.as_mut()
            .on_page_changed(|mut view| {
                view.as_mut().clear_selection();
                view.refresh();
            })
            .release();
        self.as_mut().on_zoom_changed(|view| view.refresh()).release();
        self.as_mut().on_show_regions_changed(|view| view.refresh()).release();
        self.as_mut().on_scale_mode_changed(|view| view.refresh()).release();
        self.as_mut().on_selection_start_changed(|view| view.update(&QRect::default())).release();
        self.on_selection_end_changed(|view| view.update(&QRect::default())).release();
    }
}

impl qobject::TypesetView {
    fn reload(self: Pin<&mut Self>) {
        self.request(false);
    }

    fn request(self: Pin<&mut Self>, debounce: bool) {
        let text = String::from(&self.text);
        let source = if text.is_empty() {
            let path = String::from(&self.file);
            if path.is_empty() {
                return;
            }
            Source::File(path)
        } else {
            Source::Text { text, base: String::from(&self.base_dir) }
        };
        let focus = usize::try_from(self.focus_block).ok();
        let delay = if debounce { Duration::from_millis(self.debounce_ms.max(0) as u64) } else { Duration::ZERO };
        let thread = self.qt_thread();
        self.preview.request(source, focus, delay, move |result| {
            let _ = thread.queue(move |mut view| match result {
                Ok(layout) => {
                    register_fonts(&layout);
                    let message =
                        layout.diagnostics.iter().map(|d| d.message.to_string()).collect::<Vec<_>>().join("\n");
                    let pages = layout.pages.len() as i32;
                    view.as_mut().rust_mut().preview.layout = Some(layout);
                    view.as_mut().set_page_count(pages);
                    view.as_mut().set_status(QString::from(message.as_str()));
                    view.as_mut().clear_selection();
                    view.refresh();
                }
                Err(message) => view.set_status(QString::from(message.as_str())),
            });
        });
    }

    /// 倍率の変わる値が変わったら、ページの大きさを求め直して描き直す。
    fn refresh(mut self: Pin<&mut Self>) {
        let mode = ScaleMode::parse(&String::from(&self.scale_mode));
        let size = self.current_page().map(|page| {
            let (scale, _, _) = placement(&page, mode, self.zoom, self.width(), self.height());
            (page.width.0 as f64 / 65536.0 * scale, page.height.0 as f64 / 65536.0 * scale)
        });
        if let Some((w, h)) = size {
            self.as_mut().set_content_width(w);
            self.as_mut().set_content_height(h);
        }
        self.update(&QRect::default());
    }

    fn current_page(&self) -> Option<waritsuke_core::Page> {
        let layout = self.preview.layout.as_ref()?;
        usize::try_from(self.page).ok().and_then(|p| layout.pages.get(p)).cloned()
    }

    unsafe fn paint(self: Pin<&mut Self>, painter: *mut cxx_qt_lib::QPainter) {
        let Some(layout) = &self.preview.layout else { return };
        let Some(page) = usize::try_from(self.page).ok().and_then(|p| layout.pages.get(p)) else { return };
        let mode = ScaleMode::parse(&String::from(&self.scale_mode));
        let base = crate::preview::object_base(&String::from(&self.file), &String::from(&self.base_dir));
        let painted =
            page_paint(page, &layout.colors, mode, self.zoom, (self.width(), self.height()), &base, self.show_regions);
        // SAFETY: Qt が渡す描画中の QPainter で、この呼び出しの間だけ使う。
        unsafe {
            painted.paint(painter);
        }
        if let Some((from, to)) = self.selection() {
            let rects = selection_rects(page, self.view(), from, to);
            // SAFETY: 同上。
            unsafe { paint_selection(painter, &rects) };
        }
    }

    fn view(&self) -> View {
        View {
            mode: ScaleMode::parse(&String::from(&self.scale_mode)),
            zoom: self.zoom,
            width: self.width(),
            height: self.height(),
        }
    }

    fn selection(&self) -> Option<(usize, usize)> {
        Some((usize::try_from(self.selection_start).ok()?, usize::try_from(self.selection_end).ok()?))
    }

    fn page_ref(&self) -> Option<&waritsuke_core::Page> {
        let layout = self.preview.layout.as_ref()?;
        usize::try_from(self.page).ok().and_then(|p| layout.pages.get(p))
    }

    fn glyph_at(&self, x: f64, y: f64) -> i32 {
        let Some(page) = self.page_ref() else { return -1 };
        glyph_at(page, self.view(), x, y).map_or(-1, |k| k as i32)
    }

    fn page_label(&self) -> QString {
        crate::preview::folio_label(self.page_ref())
    }

    fn page_side(&self) -> QString {
        crate::preview::side_name(self.page_ref())
    }

    fn text_glyph_count(&self) -> i32 {
        self.page_ref().map_or(0, |p| crate::select::text_glyphs(p).len() as i32)
    }

    fn selected_text(&self) -> QString {
        let (Some(page), Some((from, to))) = (self.page_ref(), self.selection()) else {
            return QString::default();
        };
        QString::from(selected_text(page, from, to).as_str())
    }

    /// 選択を解く（ページや組版の結果が変わると、字の番号が別の字を指すため）。
    fn clear_selection(mut self: Pin<&mut Self>) {
        self.as_mut().set_selection_start(-1);
        self.set_selection_end(-1);
    }

    fn copy_selection(&self) {
        let text = String::from(&self.selected_text());
        if !text.is_empty() {
            set_clipboard_text(&text);
        }
    }
}
