//! テスト用の記法の原稿を組み、ページごとの SVG を書き出す。
//!
//! 使い方：`waritsuke-render <原稿> <出力のフォルダ> [カーソルの段落の番号]`
//! `waritsuke-render --compile[=strict] <原稿> <出力のフォルダ>`：コンパイルの方式（文書全体最適化、v0.12.0 から
//! 非推奨）で組む。罰は
//! `CompileStyle::Loose`（既定）か `Strict`。`strict` では、原稿の段落末尾処理（`widow`）が 0 なら 4 にする。
//! 続けて `--empty-line=N` を書くと、空き行の罰を `N` にする（罰の値を比べるため）。
//! `waritsuke-render --pdf <原稿> <出力のフォルダ>`：SVG の代わりに XDV（`doc.xdv`）を書き、xdvipdfmx で PDF
//! （`doc.pdf`）にする。フォントは出力のフォルダの `fonts` に書き出す。
//! `waritsuke-render --regions <原稿> <出力のファイル>`：原稿のフロントマターから決まるページの領域（公開情報）
//! を、見開きの図にする。本文は使わない。
//! フォントのパスは、原稿のファイルのあるフォルダからの相対パス（絶対パスも可）。名前のフォントはシステムの
//! フォントから探す。

use std::path::Path;

use waritsuke_core::{CompileStyle, Engine, Mode};
use waritsuke_svg::{Outlines, page_svg_with};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--regions") {
        let [_, _, src, out] = args.as_slice() else {
            eprintln!("使い方：waritsuke-render --regions <原稿> <出力のファイル>");
            std::process::exit(2);
        };
        regions(src, out);
        return;
    }
    let pdf = args.get(1).map(String::as_str) == Some("--pdf");
    let args: Vec<String> = if pdf { [&args[..1], &args[2..]].concat() } else { args };
    let style = match args.get(1).map(String::as_str) {
        Some("--compile") => Some(CompileStyle::Loose),
        Some("--compile=strict") => Some(CompileStyle::Strict),
        _ => None,
    };
    let args = if style.is_some() { &args[1..] } else { &args[..] };
    let empty_line: Option<u32> =
        args.get(1).and_then(|a| a.strip_prefix("--empty-line=")).map(|v| v.parse().expect("空き行の罰"));
    let args = if empty_line.is_some() { &args[1..] } else { args };
    let [_, src, out, rest @ ..] = args else {
        eprintln!(
            "使い方：waritsuke-render [--pdf] [--compile[=strict]] <原稿> <出力のフォルダ> [カーソルの段落の番号]"
        );
        std::process::exit(2);
    };
    let mode = match style {
        Some(_) => Mode::Compile,
        None => Mode::Preview { focus: rest.first().map(|s| s.parse().expect("段落の番号")) },
    };
    let mut doc = load(src);
    let style = style.unwrap_or(CompileStyle::Loose);
    if doc.settings.rules.widow == 0 {
        doc.settings.rules.widow = style.widow();
    }
    let mut penalties = style.penalties();
    if let Some(v) = empty_line {
        penalties.empty_line = v;
    }
    let mut engine = Engine::with_penalties(penalties);
    engine.set_formulas(waritsuke_math::MathMl);
    let t = std::time::Instant::now();
    let layout = engine.layout(&doc, mode);
    eprintln!("組版：{:?}、{} ページ", t.elapsed(), layout.pages.len());
    for d in &layout.diagnostics {
        eprintln!("{src}:{}..{}: {:?}: {}", d.source.start, d.source.end, d.kind, d.message);
    }
    std::fs::create_dir_all(out).expect("出力のフォルダ");
    // 相対パスの画像の鍵は原稿のフォルダからのパスなので、書き出し先から見たパスに直す。
    let base =
        std::fs::canonicalize(Path::new(src).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
            .expect("原稿のフォルダ");
    let out_dir = std::fs::canonicalize(out).expect("出力のフォルダ");
    if pdf {
        let mut files = waritsuke_xdv::Files::new(out_dir.join("fonts"), &base);
        let xdv = match waritsuke_xdv::write(&layout, &mut files) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{src}: XDV：{e}");
                std::process::exit(1);
            }
        };
        for w in &xdv.warnings {
            eprintln!("{src}: XDV：{w}");
        }
        let (xdv_path, pdf_path) = (out_dir.join("doc.xdv"), out_dir.join("doc.pdf"));
        std::fs::write(&xdv_path, &xdv.bytes).expect("書き出し");
        let status = std::process::Command::new("xdvipdfmx")
            .arg("-q")
            .arg("-o")
            .arg(&pdf_path)
            .arg(&xdv_path)
            .status()
            .expect("xdvipdfmx を起動できない");
        if !status.success() {
            eprintln!("{src}: xdvipdfmx が失敗した：{status}");
            std::process::exit(1);
        }
        return;
    }
    let href = |key: &str| {
        let p = Path::new(key);
        if p.is_absolute() || key.contains("://") {
            return key.to_string();
        }
        relative(&out_dir, &base.join(p)).to_string_lossy().replace('\\', "/")
    };
    let mut outlines = Outlines::default();
    for (i, page) in layout.pages.iter().enumerate() {
        let path = Path::new(out).join(format!("page-{:03}.svg", i + 1));
        std::fs::write(&path, page_svg_with(&layout, page, &mut outlines, &href)).expect("書き出し");
    }
}

/// 領域の図：本文を、見開きの二ページに一行ずつの段落に替えて組む（ノンブルのあるページにするため）。
fn regions(src: &str, out: &str) {
    use waritsuke_core::{Block, Inline, PageBreak, Paragraph};
    let mut doc = load(src);
    let para = || {
        Block::Paragraph(Paragraph {
            inlines: vec![Inline::new(waritsuke_core::InlineKind::Text("\u{3000}".into()), Default::default())],
            ..Paragraph::default()
        })
    };
    // 1〜3 ページ。2・3 ページが見開き。
    doc.blocks = vec![para(), Block::PageBreak(PageBreak::Page), para(), Block::PageBreak(PageBreak::Page), para()];
    let mut engine = Engine::new();
    engine.set_formulas(waritsuke_math::MathMl);
    let layout = engine.layout(&doc, Mode::Preview { focus: None });
    let pages: Vec<_> = layout.pages.iter().skip(1).collect();
    std::fs::write(out, waritsuke_svg::regions_svg(&pages)).expect("書き出し");
}

/// `from` から `to` への相対パス（どちらも絶対パス）。
fn relative(from: &Path, to: &Path) -> std::path::PathBuf {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut r = std::path::PathBuf::new();
    for _ in common..a.len() {
        r.push("..");
    }
    for c in &b[common..] {
        r.push(c);
    }
    r
}

/// 原稿を読み、フォントを読み込んで文書にする。誤りがあれば報告して終える。
fn load(src: &str) -> waritsuke_core::Document {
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
    match manuscript.into_document(|f| fonts.load(f, base)) {
        #[cfg(feature = "highlight")]
        Ok(mut doc) => {
            let (ts, theme) = (waritsuke_highlight::TreeSitter::bundled(), waritsuke_highlight::Theme::light());
            waritsuke_highlight::highlight_blocks(&mut doc.blocks, &ts, &theme);
            doc
        }
        #[cfg(not(feature = "highlight"))]
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("{src}: フォント：{e}");
            std::process::exit(1);
        }
    }
}
