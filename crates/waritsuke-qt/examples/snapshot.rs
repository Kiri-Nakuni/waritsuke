//! 確認用：原稿を組み、各ページを Qt の描画関数（`paint_runs`）で画像に描いて PNG に保存する。
//! 使い方：`QT_QPA_PLATFORM=offscreen cargo run -p waritsuke-qt --example snapshot -- <原稿> <出力のフォルダ> [px/pt]`

use std::path::Path;

use cxx_qt_lib::QGuiApplication;
use waritsuke_core::{Engine, Mode};
use waritsuke_qt::paint::{ffi::save_png, page_rules, page_runs, register_fonts};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, src, out, rest @ ..] = args.as_slice() else {
        eprintln!("使い方：snapshot <原稿> <出力のフォルダ> [px/pt]");
        std::process::exit(2);
    };
    let scale: f64 = rest.first().map_or(2.0, |s| s.parse().expect("倍率"));
    let _app = QGuiApplication::new();
    let text = std::fs::read_to_string(src).expect("原稿");
    let base = Path::new(src).parent().unwrap_or(Path::new("."));
    let fonts = waritsuke_texlike::SystemFonts::new();
    let doc = waritsuke_texlike::parse(&text)
        .unwrap_or_else(|e| panic!("{e:?}"))
        .into_document(|f| fonts.load(f, base))
        .expect("フォント");
    let mut engine = Engine::new();
    engine.set_formulas(waritsuke_math::MathMl);
    let layout = engine.layout(&doc, Mode::Preview { focus: None });
    register_fonts(&layout);
    std::fs::create_dir_all(out).expect("出力のフォルダ");
    for (i, page) in layout.pages.iter().enumerate() {
        let (runs, glyphs) = page_runs(page, &layout.colors, scale);
        let rules = page_rules(page, &layout.colors, scale);
        let (w, h) = ((page.width.0 as f64 / 65536.0 * scale) as i32, (page.height.0 as f64 / 65536.0 * scale) as i32);
        let path = Path::new(out).join(format!("page-{:03}.png", i + 1));
        assert!(save_png(&path.to_string_lossy(), w, h, &runs, &glyphs, &rules), "保存に失敗した");
        eprintln!("{}：{} 個の並び、{} 字形", path.display(), runs.len(), glyphs.len());
    }
}
