//! テスト用の記法の原稿を組み、ページごとの SVG を書き出す。
//!
//! 使い方：`waritsuke-render <原稿> <出力のフォルダ> [カーソルの段落の番号]`
//! フォントのパスは、原稿のファイルのあるフォルダからの相対パス（絶対パスも可）。名前のフォントはシステムの
//! フォントから探す。

use std::path::Path;

use waritsuke_core::{Engine, Mode};
use waritsuke_svg::{Outlines, page_svg};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, src, out, rest @ ..] = args.as_slice() else {
        eprintln!("使い方：waritsuke-render <原稿> <出力のフォルダ> [カーソルの段落の番号]");
        std::process::exit(2);
    };
    let focus = rest.first().map(|s| s.parse().expect("段落の番号"));
    let text = std::fs::read_to_string(src).expect("原稿を読めない");
    let base = Path::new(src).parent().unwrap_or(Path::new("."));
    let manuscript = match waritsuke_texlike::parse(&text) {
        Ok(m) => m,
        Err(errs) => {
            for e in errs {
                eprintln!("{src}: {e}");
            }
            std::process::exit(1);
        }
    };
    let fonts = waritsuke_texlike::SystemFonts::new();
    let doc = match manuscript.into_document(|f| fonts.load(f, base)) {
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("{src}: フォント：{e}");
            std::process::exit(1);
        }
    };
    let mut engine = Engine::new();
    let t = std::time::Instant::now();
    let layout = engine.layout(&doc, Mode::Preview { focus });
    eprintln!("組版：{:?}、{} ページ", t.elapsed(), layout.pages.len());
    for d in &layout.diagnostics {
        eprintln!("{src}:{}..{}: {:?}: {}", d.source.start, d.source.end, d.kind, d.message);
    }
    std::fs::create_dir_all(out).expect("出力のフォルダ");
    let mut outlines = Outlines::default();
    for (i, page) in layout.pages.iter().enumerate() {
        let path = Path::new(out).join(format!("page-{:03}.svg", i + 1));
        std::fs::write(&path, page_svg(&layout, page, &mut outlines)).expect("書き出し");
    }
}
