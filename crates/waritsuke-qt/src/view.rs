//! QML の項目 `TypesetView`：テスト用の記法の原稿を読み、別のスレッドで組んで、一ページを描く。
//!
//! 組版はエンジンを持つ組版スレッドで行い、結果（`Arc<Layout>`）を GUI スレッドへ送る。原稿を読み直す依頼が
//! 重なったら、最後の依頼の結果だけを使う（世代の番号で古い結果を捨てる）。

use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QRect, QString};
use waritsuke_core::{DisplayItem, Engine, Layout, Mode, Rotation};

use crate::paint::ffi::{PaintGlyph, paint_glyphs, register_font};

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

    extern "RustQt" {
        /// テスト用の記法の原稿（`file`）を組み、`page` 番目（0 始まり）のページを項目の幅に合わせて描く。
        #[qobject]
        #[qml_element]
        #[base = QQuickPaintedItem]
        #[qproperty(QString, file)]
        #[qproperty(i32, page)]
        #[qproperty(i32, page_count)]
        #[qproperty(i32, focus_block)]
        #[qproperty(QString, status)]
        type TypesetView = super::TypesetViewRust;
    }

    unsafe extern "RustQt" {
        /// 原稿を読み直して組み直す。
        #[qinvokable]
        fn reload(self: Pin<&mut TypesetView>);

        #[cxx_override]
        unsafe fn paint(self: Pin<&mut TypesetView>, painter: *mut QPainter);

        #[inherit]
        fn update(self: Pin<&mut TypesetView>, rect: &QRect);

        #[inherit]
        fn width(self: &TypesetView) -> f64;
    }

    impl cxx_qt::Threading for TypesetView {}
    impl cxx_qt::Initialize for TypesetView {}
}

/// `TypesetView` の Rust の側の状態。
pub struct TypesetViewRust {
    file: QString,
    page: i32,
    page_count: i32,
    focus_block: i32,
    status: QString,
    /// 組版スレッドと共有するエンジン（段落のキャッシュを持つので、組み直しの間で使い回す）。
    engine: Arc<Mutex<Engine>>,
    /// 最後に受け取った組版の結果。
    layout: Option<Arc<Layout>>,
    /// 組み直しの依頼の世代。古い依頼の結果を捨てるのに使う。
    request: Arc<AtomicU64>,
}

impl Default for TypesetViewRust {
    fn default() -> Self {
        TypesetViewRust {
            file: QString::default(),
            page: 0,
            page_count: 0,
            focus_block: -1,
            status: QString::default(),
            engine: Arc::new(Mutex::new(Engine::new())),
            layout: None,
            request: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl cxx_qt::Initialize for qobject::TypesetView {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_file_changed(|view| view.reload()).release();
        self.as_mut().on_focus_block_changed(|view| view.reload()).release();
        self.on_page_changed(|view| view.update(&QRect::default())).release();
    }
}

impl qobject::TypesetView {
    fn reload(self: Pin<&mut Self>) {
        let path = String::from(&self.file);
        if path.is_empty() {
            return;
        }
        let focus = usize::try_from(self.focus_block).ok();
        let engine = self.engine.clone();
        let request = self.request.clone();
        let generation = request.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = typeset(&path, focus, &engine);
            if request.load(Ordering::SeqCst) != generation {
                return; // 新しい依頼が来ている
            }
            let _ = thread.queue(move |mut view| match result {
                Ok(layout) => {
                    for f in &layout.fonts {
                        register_font(f.id().value() as u64, f.bytes());
                    }
                    let message = layout.diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n");
                    let pages = layout.pages.len() as i32;
                    view.as_mut().rust_mut().layout = Some(layout);
                    view.as_mut().set_page_count(pages);
                    view.as_mut().set_status(QString::from(message.as_str()));
                    view.update(&QRect::default());
                }
                Err(message) => view.set_status(QString::from(message.as_str())),
            });
        });
    }

    unsafe fn paint(self: Pin<&mut Self>, painter: *mut cxx_qt_lib::QPainter) {
        let Some(layout) = &self.layout else { return };
        let Some(page) = usize::try_from(self.page).ok().and_then(|p| layout.pages.get(p)) else { return };
        // ページの幅を項目の幅に合わせる。
        let scale = self.width() / (page.width.0 as f64 / 65536.0);
        let px = |sp: waritsuke_core::Sp| sp.0 as f64 / 65536.0 * scale;
        let mut glyphs = Vec::new();
        for item in &page.items {
            let DisplayItem::Glyphs(run) = item else { continue };
            for g in &run.glyphs {
                glyphs.push(PaintGlyph {
                    font: run.font.value() as u64,
                    size: px(run.size),
                    rotated: run.rotation == Rotation::Clockwise90,
                    id: g.id,
                    x: px(g.x),
                    y: px(g.y),
                });
            }
        }
        // SAFETY: Qt が渡す描画中の QPainter で、この呼び出しの間だけ使う。
        unsafe { paint_glyphs(painter, &glyphs) };
    }
}

/// 原稿を読み、組む（組版スレッドで呼ぶ）。
fn typeset(path: &str, focus: Option<usize>, engine: &Mutex<Engine>) -> Result<Arc<Layout>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let base = Path::new(path).parent().unwrap_or(Path::new("."));
    let manuscript = waritsuke_texlike::parse(&text)
        .map_err(|errs| errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?;
    let doc = manuscript.into_document(|p| std::fs::read(base.join(p))).map_err(|e| format!("フォント：{e}"))?;
    let mut engine = engine.lock().map_err(|_| "エンジンが使えない".to_owned())?;
    Ok(Arc::new(engine.layout(&doc, Mode::Preview { focus })))
}
