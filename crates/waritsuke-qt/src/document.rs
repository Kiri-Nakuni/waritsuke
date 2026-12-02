//! `TypesetDocument`：組版の結果を持つ、表示を持たない QObject。Widgets の項目（`cpp/widget.h` の
//! `waritsuke::TypesetWidget`）は、これを描く。原稿と依頼の扱いは QML の項目 `TypesetView` と同じ
//! （`crate::preview`）。

use std::pin::Pin;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::paint::ffi::{paint_paper, paint_runs};
use crate::paint::register_fonts;
use crate::preview::{Preview, ScaleMode, Source, page_paint};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!(<QtGui/QPainter>);
        type QPainter = cxx_qt_lib::QPainter;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// テスト用の記法の原稿と、その組版の結果。原稿は `text`（空でなければ。フォントのパスは `baseDir`
        /// から）か `file`。`text` の変更は `debounceMs` の間に次の変更がなければ組む。
        #[qobject]
        #[qml_element]
        #[qproperty(QString, file)]
        #[qproperty(QString, text)]
        #[qproperty(QString, base_dir)]
        #[qproperty(i32, debounce_ms)]
        #[qproperty(i32, focus_block)]
        #[qproperty(i32, page_count)]
        #[qproperty(QString, status)]
        type TypesetDocument = super::TypesetDocumentRust;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// 組版の結果が変わった。
        #[qsignal]
        fn layout_changed(self: Pin<&mut TypesetDocument>);

        /// 待たずに組み直す。
        #[qinvokable]
        fn reload(self: Pin<&mut TypesetDocument>);

        /// `page` 番目のページの大きさ（pt）。ページがなければ 0。
        #[qinvokable]
        fn page_width_pt(self: &TypesetDocument, page: i32) -> f64;
        #[qinvokable]
        fn page_height_pt(self: &TypesetDocument, page: i32) -> f64;

        /// `page` 番目のページを、幅 `width`・高さ `height`（px）の領域に描く。`scale_mode` は `"width"`・
        /// `"page"`・`"fixed"`（`zoom` px / pt）。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        #[qinvokable]
        unsafe fn paint_page(
            self: &TypesetDocument,
            painter: *mut QPainter,
            page: i32,
            width: f64,
            height: f64,
            scale_mode: &QString,
            zoom: f64,
        );
    }

    impl cxx_qt::Threading for TypesetDocument {}
    impl cxx_qt::Initialize for TypesetDocument {}
}

pub struct TypesetDocumentRust {
    file: QString,
    text: QString,
    base_dir: QString,
    debounce_ms: i32,
    focus_block: i32,
    page_count: i32,
    status: QString,
    preview: Preview,
}

impl Default for TypesetDocumentRust {
    fn default() -> Self {
        TypesetDocumentRust {
            file: QString::default(),
            text: QString::default(),
            base_dir: QString::default(),
            debounce_ms: 300,
            focus_block: -1,
            page_count: 0,
            status: QString::default(),
            preview: Preview::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::TypesetDocument {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_file_changed(|d| d.reload()).release();
        self.as_mut().on_text_changed(|d| d.request(true)).release();
        self.on_focus_block_changed(|d| d.request(true)).release();
    }
}

impl qobject::TypesetDocument {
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
            let _ = thread.queue(move |mut doc| match result {
                Ok(layout) => {
                    register_fonts(&layout);
                    let message = layout.diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n");
                    let pages = layout.pages.len() as i32;
                    doc.as_mut().rust_mut().preview.layout = Some(layout);
                    doc.as_mut().set_page_count(pages);
                    doc.as_mut().set_status(QString::from(message.as_str()));
                    doc.layout_changed();
                }
                Err(message) => doc.set_status(QString::from(message.as_str())),
            });
        });
    }

    fn page(&self, page: i32) -> Option<&waritsuke_core::Page> {
        let layout = self.preview.layout.as_ref()?;
        usize::try_from(page).ok().and_then(|p| layout.pages.get(p))
    }

    fn page_width_pt(&self, page: i32) -> f64 {
        self.page(page).map_or(0.0, |p| p.width.0 as f64 / 65536.0)
    }

    fn page_height_pt(&self, page: i32) -> f64 {
        self.page(page).map_or(0.0, |p| p.height.0 as f64 / 65536.0)
    }

    unsafe fn paint_page(
        &self,
        painter: *mut cxx_qt_lib::QPainter,
        page: i32,
        width: f64,
        height: f64,
        scale_mode: &QString,
        zoom: f64,
    ) {
        let Some(page) = self.page(page) else { return };
        let mode = ScaleMode::parse(&String::from(scale_mode));
        let (runs, glyphs, [x, y, w, h]) = page_paint(page, mode, zoom, width, height);
        // SAFETY: 呼び出し側の約束（描画中の有効な QPainter）。
        unsafe {
            paint_paper(painter, x, y, w, h);
            paint_runs(painter, &runs, &glyphs);
        }
    }
}
