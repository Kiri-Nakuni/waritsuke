//! QML の項目と Widgets の項目が共有する、組版の依頼と描画の倍率の処理。
//!
//! 組版はエンジンを持つ組版スレッドで行い、結果（`Arc<Layout>`）を GUI スレッドへ送る。依頼が重なったら、
//! 最後の依頼の結果だけを使う（世代の番号で古い結果を捨てる）。原稿の文字列の変更は、待ち時間（`delay`）の間
//! 次の変更がなければ組む（打鍵のたびには組まない）。

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use waritsuke_core::{Engine, Layout, Mode, Page, PageSide};
use waritsuke_texlike::SystemFonts;

use crate::paint::ffi::{paint_objects, paint_paper, paint_regions, paint_rules, paint_runs, paint_waves};
use crate::paint::{
    PaintGlyph, PaintObject, PaintRegion, PaintRun, page_objects, page_regions, page_rules, page_runs, page_waves,
};
use crate::select;

/// 原稿の在りか。
#[derive(Clone, Debug)]
pub enum Source {
    /// ファイル。フォントのパスはファイルのフォルダから。
    File(String),
    /// 文字列。フォントのパスは `base` のフォルダから。
    Text { text: String, base: String },
}

/// 外部オブジェクトの相対パスの起点：`base_dir` があればそこ、なければ原稿のファイル `file` のフォルダ。
pub fn object_base(file: &str, base_dir: &str) -> std::path::PathBuf {
    if !base_dir.is_empty() {
        return base_dir.into();
    }
    Path::new(file).parent().map(Path::to_path_buf).unwrap_or_default()
}

/// 組版の依頼の状態。
pub struct Preview {
    /// 組版スレッドと共有するエンジン（段落のキャッシュを持つので、組み直しの間で使い回す）。
    engine: Arc<Mutex<Engine>>,
    /// 最後に受け取った組版の結果。
    pub layout: Option<Arc<Layout>>,
    /// 依頼の世代。
    request: Arc<AtomicU64>,
}

impl Default for Preview {
    fn default() -> Self {
        let mut engine = Engine::new();
        engine.set_formulas(waritsuke_math::MathMl);
        Self { engine: Arc::new(Mutex::new(engine)), layout: None, request: Arc::default() }
    }
}

impl Preview {
    /// 組版を依頼する。`delay` だけ待って次の依頼がなければ組み、結果を `deliver` に渡す（組版スレッドから
    /// 呼ぶので、GUI スレッドへ送るのは `deliver` の役目）。新しい依頼が来ていれば、何も渡さない。
    pub fn request<F>(&self, source: Source, focus: Option<usize>, delay: Duration, deliver: F)
    where
        F: FnOnce(Result<Arc<Layout>, String>) + Send + 'static,
    {
        let engine = self.engine.clone();
        let request = self.request.clone();
        let generation = request.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            let current = || request.load(Ordering::SeqCst) == generation;
            if !current() {
                return;
            }
            let result = typeset(&source, focus, &engine);
            if current() {
                deliver(result);
            }
        });
    }
}

/// 描画の倍率の決め方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleMode {
    /// ページの幅を描画の領域の幅に合わせる。
    FitWidth,
    /// ページの全体を描画の領域に収める（中央に置く）。
    FitPage,
    /// 決まった倍率（px / pt）。領域より小さければ中央に置く。
    Fixed,
}

impl ScaleMode {
    /// `"width"`・`"page"`・`"fixed"`。知らない名前は `FitWidth`。
    pub fn parse(name: &str) -> ScaleMode {
        match name {
            "page" => ScaleMode::FitPage,
            "fixed" => ScaleMode::Fixed,
            _ => ScaleMode::FitWidth,
        }
    }
}

fn pt(sp: waritsuke_core::Sp) -> f64 {
    sp.0 as f64 / 65536.0
}

/// ページを幅 `w`・高さ `h`（px）の領域に描くときの、倍率（px / pt）とページの左上の位置。
pub fn placement(page: &Page, mode: ScaleMode, zoom: f64, w: f64, h: f64) -> (f64, f64, f64) {
    let (pw, ph) = (pt(page.width), pt(page.height));
    let scale = match mode {
        ScaleMode::FitWidth => w / pw,
        ScaleMode::FitPage => (w / pw).min(h / ph),
        ScaleMode::Fixed => zoom,
    };
    let x = ((w - pw * scale) / 2.0).max(0.0);
    let y = if mode == ScaleMode::FitWidth { 0.0 } else { ((h - ph * scale) / 2.0).max(0.0) };
    (scale, x, y)
}

/// ページの描画の列（px）。
pub struct PagePaint {
    pub runs: Vec<PaintRun>,
    pub glyphs: Vec<PaintGlyph>,
    /// 罫（x, y, 幅, 高さ を続けた列）。
    pub rules: Vec<f64>,
    /// 波線（[`page_waves`] の列）。
    pub waves: Vec<f64>,
    /// ページの矩形（x, y, 幅, 高さ）。
    pub paper: [f64; 4],
    /// ページの地の色（0xAARRGGBB。塗らないなら透明）。
    pub paper_color: u32,
    /// 本文の下に描く外部オブジェクトと、本文と上に描くもの。
    pub under: Vec<PaintObject>,
    pub over: Vec<PaintObject>,
    /// ページの領域（確認用。描かないときは空）。
    pub regions: Vec<PaintRegion>,
}

impl PagePaint {
    /// 地、下に描く外部オブジェクト、字形、罫、外部オブジェクト、領域の順に描く。
    ///
    /// # Safety
    ///
    /// `painter` は描画中の有効な QPainter で、呼び出しの間だけ使う。
    pub unsafe fn paint(&self, painter: *mut cxx_qt_lib::QPainter) {
        let [x, y, w, h] = self.paper;
        // SAFETY: 呼び出し側の約束。
        unsafe {
            paint_paper(painter, x, y, w, h, self.paper_color);
            // 箱の枠は、領域を描くとき（確認用の表示）だけ。
            let frames = !self.regions.is_empty();
            paint_objects(painter, &self.under, frames);
            paint_runs(painter, &self.runs, &self.glyphs);
            paint_rules(painter, &self.rules);
            paint_waves(painter, &self.waves);
            paint_objects(painter, &self.over, frames);
            paint_regions(painter, &self.regions);
        }
    }
}

/// ページを描画の列にする（`placement` の倍率と位置で）。外部オブジェクトの相対パスは `base` から。
/// `regions` ならページの領域も描く。
pub fn page_paint(
    page: &Page,
    colors: &[waritsuke_core::ColorEntry],
    mode: ScaleMode,
    zoom: f64,
    (w, h): (f64, f64),
    base: &Path,
    regions: bool,
) -> PagePaint {
    let (scale, x, y) = placement(page, mode, zoom, w, h);
    let (runs, mut glyphs) = page_runs(page, colors, scale);
    for g in &mut glyphs {
        g.x += x;
        g.y += y;
    }
    let mut rules = page_rules(page, colors, scale);
    for r in rules.chunks_mut(5) {
        r[0] += x;
        r[1] += y;
    }
    let waves = page_waves(page, colors, scale, (x, y));
    let (mut under, mut over) = page_objects(page, scale, base);
    for o in under.iter_mut().chain(&mut over) {
        o.x += x;
        o.y += y;
        // 描く範囲を限る矩形も同じだけずらす（幅が負なら限らない）。
        if o.clip_width >= 0.0 {
            o.clip_x += x;
            o.clip_y += y;
        }
    }
    let mut regions = if regions { page_regions(page, scale) } else { Vec::new() };
    for r in &mut regions {
        r.x += x;
        r.y += y;
    }
    PagePaint {
        runs,
        glyphs,
        rules,
        waves,
        paper: [x, y, pt(page.width) * scale, pt(page.height) * scale],
        paper_color: page.color.map_or(0, |c| crate::paint::argb(colors, Some(c))),
        under,
        over,
        regions,
    }
}

/// 選択の値の組（描画の領域の大きさと倍率）。`glyph_at`・`selection_rects` に渡す。
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub mode: ScaleMode,
    pub zoom: f64,
    pub width: f64,
    pub height: f64,
}

/// 描画の領域の位置（px）に最も近い本文の字形の、読む順の番号（[`select::text_glyphs`] の中の）。
pub fn glyph_at(page: &Page, view: View, x: f64, y: f64) -> Option<usize> {
    let (scale, ox, oy) = placement(page, view.mode, view.zoom, view.width, view.height);
    select::hit(&select::text_glyphs(page), (x - ox) / scale, (y - oy) / scale)
}

/// `from` から `to` までの字形の矩形（px。x, y, 幅, 高さ を続けた列）。
pub fn selection_rects(page: &Page, view: View, from: usize, to: usize) -> Vec<f64> {
    let (scale, ox, oy) = placement(page, view.mode, view.zoom, view.width, view.height);
    let (a, b) = (from.min(to), from.max(to));
    select::text_glyphs(page)
        .iter()
        .take(b + 1)
        .skip(a)
        .flat_map(|g| {
            let [x, y, w, h] = g.rect;
            [ox + x * scale, oy + y * scale, w * scale, h * scale]
        })
        .collect()
}

/// `from` から `to` までの字形の文字列。
pub fn selected_text(page: &Page, from: usize, to: usize) -> String {
    let glyphs = select::text_glyphs(page);
    if glyphs.is_empty() {
        return String::new();
    }
    let last = glyphs.len() - 1;
    select::text(page, &glyphs, from.min(last), to.min(last))
}

/// 原稿を読み、組む（組版スレッドで呼ぶ）。
fn typeset(source: &Source, focus: Option<usize>, engine: &Mutex<Engine>) -> Result<Arc<Layout>, String> {
    let (text, base) = match source {
        Source::File(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            (text, Path::new(path).parent().unwrap_or(Path::new(".")).to_path_buf())
        }
        Source::Text { text, base } => (text.clone(), Path::new(base).to_path_buf()),
    };
    let manuscript = waritsuke_texlike::parse(&text)
        .map_err(|errs| errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?;
    // システムのフォントの一覧は、作るのに時間がかかるので、プロセスで一つを使い回す。
    static FONTS: SystemFonts = SystemFonts::new();
    let mut doc = manuscript.into_document(|f| FONTS.load(f, &base)).map_err(|e| format!("フォント：{e}"))?;
    // コードブロックの色分け。文法の問い合わせを読むのに時間がかかるので、プロセスで一つを使い回す。
    static HIGHLIGHT: std::sync::LazyLock<(waritsuke_highlight::TreeSitter, waritsuke_highlight::Theme)> =
        std::sync::LazyLock::new(|| (waritsuke_highlight::TreeSitter::bundled(), waritsuke_highlight::Theme::light()));
    waritsuke_highlight::highlight_blocks(&mut doc.blocks, &HIGHLIGHT.0, &HIGHLIGHT.1);
    let mut engine = engine.lock().map_err(|_| "エンジンが使えない".to_owned())?;
    Ok(Arc::new(engine.layout(&doc, Mode::Preview { focus })))
}

/// ページのノンブルの文字列。ページかノンブルがなければ空。
pub fn folio_label(page: Option<&Page>) -> cxx_qt_lib::QString {
    page.and_then(|p| p.folio).map_or_else(Default::default, |f| cxx_qt_lib::QString::from(f.label().as_str()))
}

/// ページの見開きの左右の名前（`"left"`・`"right"`）。ページか左右がなければ空。
pub fn side_name(page: Option<&Page>) -> cxx_qt_lib::QString {
    let name = match page.and_then(|p| p.place).map(|p| p.side) {
        Some(PageSide::Left) => "left",
        Some(PageSide::Right) => "right",
        None => "",
    };
    cxx_qt_lib::QString::from(name)
}
