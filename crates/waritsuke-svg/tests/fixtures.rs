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
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(!layout.pages.is_empty(), "{name}");
        assert!(layout.diagnostics.is_empty(), "{name}: {:?}", layout.diagnostics);
        laid_out += 1;
    }
    eprintln!("{laid_out}/{} の原稿を組んだ", paths.len());
}
