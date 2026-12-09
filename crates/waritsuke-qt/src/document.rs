//! `TypesetDocument`：組版の結果を持つ、表示を持たない QObject。Widgets の項目（`cpp/widget.h` の
//! `waritsuke::TypesetWidget`）は、これを描く。原稿と依頼の扱いは QML の項目 `TypesetView` と同じ
//! （`crate::preview`）。

use std::pin::Pin;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::paint::ffi::paint_selection;
use crate::paint::register_fonts;
use crate::preview::{Preview, ScaleMode, Source, View, glyph_at, page_paint, selected_text, selection_rects};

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

        /// `page` 番目のページのノンブルの文字列（ページの数とは別に数える）。ノンブルがなければ空。
        #[qinvokable]
        fn page_label(self: &TypesetDocument, page: i32) -> QString;

        /// `page` 番目のページの見開きの左右：`"left"`・`"right"`。ページなしのモードでは空。
        #[qinvokable]
        fn page_side(self: &TypesetDocument, page: i32) -> QString;

        /// `page` 番目のページの大きさ（pt）。ページがなければ 0。
        #[qinvokable]
        fn page_width_pt(self: &TypesetDocument, page: i32) -> f64;
        #[qinvokable]
        fn page_height_pt(self: &TypesetDocument, page: i32) -> f64;

        /// `page` 番目のページを、幅 `width`・高さ `height`（px）の領域に描く。`scale_mode` は `"width"`・
        /// `"page"`・`"fixed"`（`zoom` px / pt）。`regions` ならページの領域（公開情報）の枠と名前も描く。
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
            regions: bool,
        );

        /// `page` 番目のページを `paint_page` と同じ大きさ・倍率で描いたときの、位置（px）に最も近い本文の字の
        /// 番号（ページの中の読む順。選択に使う）。字がなければ -1。
        #[qinvokable]
        fn glyph_at(
            self: &TypesetDocument,
            page: i32,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            scale_mode: &QString,
            zoom: f64,
        ) -> i32;

        /// 原稿 `text` の `line` 行目（0 始まり）にかかる段落の番号（`focus_block` に使う。コアの段落の番号と同じ
        /// 数え方）。段落にかからない行は -1。原稿を読めなければ今の `focus_block`。
        #[qinvokable]
        fn paragraph_at(self: &TypesetDocument, text: &QString, line: i32) -> i32;

        /// `page` 番目のページの本文の字の数（`glyph_at` の番号の上限）。
        #[qinvokable]
        fn text_glyph_count(self: &TypesetDocument, page: i32) -> i32;

        /// `page` 番目のページの、`from` から `to` までの本文の字の文字列（ルビ・圏点・行末のハイフンを除く。
        /// 段落の区切りと強制改行は改行、欧文の語の間は空白）。
        #[qinvokable]
        fn selected_text(self: &TypesetDocument, page: i32, from: i32, to: i32) -> QString;

        /// `from` から `to` までの字を、選んだ色で描く（`paint_page` の後に、同じ値で呼ぶ）。
        ///
        /// # Safety
        ///
        /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
        #[qinvokable]
        unsafe fn paint_selection(
            self: &TypesetDocument,
            painter: *mut QPainter,
            page: i32,
            width: f64,
            height: f64,
            scale_mode: &QString,
            zoom: f64,
            from: i32,
            to: i32,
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
                    let message =
                        layout.diagnostics.iter().map(|d| d.message.to_string()).collect::<Vec<_>>().join("\n");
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

    fn page_label(&self, page: i32) -> QString {
        crate::preview::folio_label(self.page(page))
    }

    fn page_side(&self, page: i32) -> QString {
        crate::preview::side_name(self.page(page))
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
        regions: bool,
    ) {
        let Some(page) = self.page(page) else { return };
        let colors = self.preview.layout.as_ref().map_or(&[][..], |l| &l.colors[..]);
        let mode = ScaleMode::parse(&String::from(scale_mode));
        let base = crate::preview::object_base(&String::from(&self.file), &String::from(&self.base_dir));
        let painted = page_paint(page, colors, mode, zoom, (width, height), &base, regions);
        // SAFETY: 呼び出し側の約束（描画中の有効な QPainter）。
        unsafe {
            painted.paint(painter);
        }
    }

    fn glyph_at(&self, page: i32, x: f64, y: f64, width: f64, height: f64, scale_mode: &QString, zoom: f64) -> i32 {
        let Some(page) = self.page(page) else { return -1 };
        let view = View { mode: ScaleMode::parse(&String::from(scale_mode)), zoom, width, height };
        glyph_at(page, view, x, y).map_or(-1, |k| k as i32)
    }

    fn paragraph_at(&self, text: &QString, line: i32) -> i32 {
        let text = String::from(text);
        let Some((start, line_text)) = usize::try_from(line).ok().and_then(|l| {
            let mut at = 0;
            text.split('\n').enumerate().find_map(|(i, s)| {
                let found = (i == l).then_some((at, s));
                at += s.len() + 1;
                found
            })
        }) else {
            return -1;
        };
        let Ok(doc) = waritsuke_texlike::parse(&text)
            .map_err(|_| ())
            .and_then(|m| m.into_document(|_| Ok::<_, ()>(waritsuke_core::FontData::new(Vec::new()))))
        else {
            return self.focus_block;
        };
        let end = start + line_text.len();
        doc.paragraph_in(start as u32, end as u32).map_or(-1, |k| k as i32)
    }

    fn text_glyph_count(&self, page: i32) -> i32 {
        self.page(page).map_or(0, |p| crate::select::text_glyphs(p).len() as i32)
    }

    fn selected_text(&self, page: i32, from: i32, to: i32) -> QString {
        let (Some(page), Ok(from), Ok(to)) = (self.page(page), usize::try_from(from), usize::try_from(to)) else {
            return QString::default();
        };
        QString::from(selected_text(page, from, to).as_str())
    }

    unsafe fn paint_selection(
        &self,
        painter: *mut cxx_qt_lib::QPainter,
        page: i32,
        width: f64,
        height: f64,
        scale_mode: &QString,
        zoom: f64,
        from: i32,
        to: i32,
    ) {
        let (Some(page), Ok(from), Ok(to)) = (self.page(page), usize::try_from(from), usize::try_from(to)) else {
            return;
        };
        let view = View { mode: ScaleMode::parse(&String::from(scale_mode)), zoom, width, height };
        let rects = selection_rects(page, view, from, to);
        // SAFETY: 呼び出し側の約束（描画中の有効な QPainter）。
        unsafe { paint_selection(painter, &rects) };
    }
}
