//! `tests/fixtures` の原稿（機能の見本を兼ねる）が、解析の誤りも組版の診断もなく組めること。
//!
//! フォントを読めない原稿は飛ばし、飛ばした原稿と組んだ数を標準エラーに書く（原稿のフォントは TeX Live の
//! パスなので、CI では全部飛ばす。通ったことだけで判断しない）。

use std::path::Path;

use waritsuke_core::{Engine, Mode};

#[test]
fn fixtures_lay_out_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("tests/fixtures")
        .map(|e| e.expect("項目").path())
        .filter(|p| p.extension().is_some_and(|e| e == "tex"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let fonts = waritsuke_texlike::SystemFonts::new();
    let mut laid_out = 0;
    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy();
        let text = std::fs::read_to_string(path).unwrap();
        let manuscript = match waritsuke_texlike::parse(&text) {
            Ok(m) => m,
            Err(errs) => panic!("{name}: 解析の誤り：{errs:?}"),
        };
        let doc = match manuscript.into_document(|f| fonts.load(f, &dir)) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{name}: フォントがないので飛ばす：{e}");
                continue;
            }
        };
        let mut engine = Engine::new();
        engine.set_formulas(waritsuke_math::MathMl);
        let layout = engine.layout(&doc, Mode::Preview { focus: None });
        assert!(!layout.pages.is_empty(), "{name}");
        assert!(layout.diagnostics.is_empty(), "{name}: {:?}", layout.diagnostics);
        laid_out += 1;
    }
    eprintln!("{laid_out}/{} の原稿を組んだ", paths.len());
}

/// 構造の節の中身の SVG を、節の断片の矩形にそのまま描く。
#[test]
fn special_content_is_drawn() {
    use waritsuke_core::{Block, InlineSpan, Special, SpecialRole};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let text = std::fs::read_to_string(dir.join("sample-tate.tex")).unwrap();
    let fonts = waritsuke_texlike::SystemFonts::new();
    let Ok(mut doc) = waritsuke_texlike::parse(&text).unwrap().into_document(|f| fonts.load(f, &dir)) else {
        eprintln!("フォントがないので飛ばす");
        return;
    };
    let p = doc.blocks.iter_mut().find_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None }).unwrap();
    p.spans.push(InlineSpan { range: 0..1, special: Special::new(SpecialRole::Formula, "式") });
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let (page, _) = layout.specials[0].fragments[0];
    let content = r#"<svg viewBox="0 0 1 1"><rect width="1" height="1"/></svg>"#;
    let svg = waritsuke_svg::page_svg_special(
        &layout,
        &layout.pages[page as usize],
        &mut waritsuke_svg::Outlines::default(),
        &|k| k.to_string(),
        &|s| (s.key == "式").then(|| content.to_string()),
    );
    assert!(svg.contains(&format!(r#"overflow="visible">{content}</svg>"#)), "{svg}");
}
