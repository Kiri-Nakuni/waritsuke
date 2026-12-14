//! XDV の書き出し：ファイルの形（前置部・ページのつながり・後置部）、色・リンク・紙の大きさの special、書けない
//! ものの知らせ。xdvipdfmx があれば PDF にできることも確かめる。
//!
//! フォントは TeX Live のパス（`tests/fixtures` と同じ）。読めなければ飛ばす（CI では飛ぶ）。

use std::path::{Path, PathBuf};

use waritsuke_core::{DisplayItem, Engine, Layout, Mode};
use waritsuke_xdv::{Files, Open, Options, PageDirection, PageLayout, PageMode, Warning, Zoom};

const FONTS: &str = "/usr/local/texlive/2026/texmf-dist/fonts/opentype";

/// 横組・ページありの原稿を組む。フォントがなければ `None`。
fn layout(body: &str) -> Option<Layout> {
    layout_in("yoko", body)
}

fn layout_in(direction: &str, body: &str) -> Option<Layout> {
    let ja = format!("{FONTS}/public/haranoaji/HaranoAjiMincho-Regular.otf");
    let latin = format!("{FONTS}/public/tex-gyre/texgyretermes-regular.otf");
    if !Path::new(&ja).exists() || !Path::new(&latin).exists() {
        return None;
    }
    let src = format!(
        "---\ndirection = {direction}\nfontsize = 10pt\nchars = 20\nbaselineskip = 16pt\nlines = 10\npaper = 105mm x 148mm\n\
         head = 15mm\ngutter = 15mm\njafont = {ja}\nfont = {latin}\n---\n{body}"
    );
    let fonts = waritsuke_texlike::SystemFonts::new();
    let doc = waritsuke_texlike::parse(&src).unwrap().into_document(|f| fonts.load(f, Path::new("."))).unwrap();
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(layout.diagnostics.is_empty(), "{:?}", layout.diagnostics);
    Some(layout)
}

/// 試験ごとの作業のフォルダ。
fn work_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("waritsuke-xdv-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// ページの `bop` の位置（後置部から前へたどる）。
fn pages(b: &[u8]) -> Vec<usize> {
    let end = b.iter().rposition(|&c| c != 0xDF).unwrap();
    assert_eq!(b[end], 7, "post_post の版");
    assert_eq!(b[end - 5], 249, "post_post");
    let post = i32_at(b, end - 4) as usize;
    assert_eq!(b[post], 248, "post");
    let mut out = Vec::new();
    let mut bop = i32_at(b, post + 1);
    while bop >= 0 {
        assert_eq!(b[bop as usize], 139, "bop");
        out.push(bop as usize);
        bop = i32_at(b, bop as usize + 41);
    }
    out.reverse();
    out
}

fn contains(b: &[u8], s: &str) -> usize {
    b.windows(s.len()).filter(|w| *w == s.as_bytes()).count()
}

/// ファイルの形と special：ページのつながり、紙の大きさ、色、URI とアンカーへのリンク、ない外部オブジェクト、
/// 不透明度。
#[test]
fn structure_and_specials() {
    let Some(mut layout) = layout(
        "\\textcolor{red}{赤}と\\href{https://example.com/}{外}と\\href{x}{内}。\\object[lines=1, length=1zw]{none.png}\n\n\\newpage\n\\label{x}次のページ。",
    ) else {
        return;
    };
    assert_eq!(layout.pages.len(), 2);
    let dir = work_dir("structure");
    let mut files = Files::new(dir.join("fonts"), &dir);
    let xdv = waritsuke_xdv::write(&layout, &mut files).unwrap();
    let b = &xdv.bytes;
    assert_eq!(&b[..2], &[247, 7], "pre と版");
    assert_eq!(b.len() % 4, 0);
    assert!(b.len() - b.iter().rposition(|&c| c != 0xDF).unwrap() > 4, "0xDF は 4 個以上");
    assert_eq!(pages(b).len(), 2);
    assert_eq!(contains(b, "pdf:pagesize width 298.7"), 2, "105 mm = 298.75 pt");
    assert_eq!(contains(b, "color push rgb 1 0 0"), 1);
    assert_eq!(contains(b, "/URI (https://example.com/)"), 1);
    assert_eq!(contains(b, "/Dest [@page2 "), 1);
    assert_eq!(xdv.warnings, [Warning::ObjectMissing { page: 0, key: "none.png".into() }]);
    // 使ったフォント（和文だけ）を書き出す。
    assert_eq!(std::fs::read_dir(dir.join("fonts")).unwrap().count(), 1);

    // 塗りの不透明度は書かずに知らせる。
    for item in &mut layout.pages[0].items {
        if let DisplayItem::Glyphs(run) = item
            && let Some(p) = &mut run.fill
        {
            p.alpha.0 /= 2;
        }
    }
    let xdv = waritsuke_xdv::write(&layout, &mut files).unwrap();
    assert!(xdv.warnings.contains(&Warning::Transparency { page: 0 }), "{:?}", xdv.warnings);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// xdvipdfmx で PDF にでき、字が取り出せる（xdvipdfmx・pdftotext がなければ飛ばす）。
#[test]
fn converts_with_xdvipdfmx() {
    let has = |cmd: &str| std::process::Command::new(cmd).arg("-v").output().is_ok();
    if !has("xdvipdfmx") {
        return;
    }
    let Some(layout) = layout("縦横の\\textcolor{blue}{見本}。Waritsuke") else { return };
    let dir = work_dir("pdf");
    let mut files = Files::new(dir.join("fonts"), &dir);
    let xdv = waritsuke_xdv::write(&layout, &mut files).unwrap();
    assert!(xdv.warnings.is_empty(), "{:?}", xdv.warnings);
    let (xdv_path, pdf_path) = (dir.join("doc.xdv"), dir.join("doc.pdf"));
    std::fs::write(&xdv_path, &xdv.bytes).unwrap();
    let out = std::process::Command::new("xdvipdfmx").arg("-o").arg(&pdf_path).arg(&xdv_path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(std::fs::read(&pdf_path).unwrap().starts_with(b"%PDF"));
    if has("pdftotext") {
        let text = std::process::Command::new("pdftotext").arg(&pdf_path).arg("-").output().unwrap();
        let text = String::from_utf8_lossy(&text.stdout);
        assert!(text.contains("縦横の見本。Waritsuke"), "{text}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn formula_font() {
    use waritsuke_core::{FormulaContext, FormulaItem, FormulaLayout, Formulas, Sp};
    struct TestFormulas;
    impl Formulas for TestFormulas {
        fn layout(&self, _: &str, cx: &FormulaContext<'_>) -> Result<FormulaLayout, String> {
            Ok(FormulaLayout {
                width: cx.size,
                ascent: cx.size,
                descent: Sp::ZERO,
                items: vec![FormulaItem::Glyph { id: 1, x: Sp::ZERO, y: Sp::ZERO, size: cx.size, fill: None }],
                problems: vec![],
            })
        }
    }
    let src = format!(
        "---\nmode = unpaged\nchars = 20\nbaselineskip = 18pt\n\
        jafont = {FONTS}/public/haranoaji/HaranoAjiMincho-Regular.otf\n\
        font = {FONTS}/public/tex-gyre/texgyretermes-regular.otf\n\
        mathfont = {FONTS}/public/stix2-otf/STIXTwoMath-Regular.otf\n---\n\\formula{{x}}"
    );
    let fonts = waritsuke_texlike::SystemFonts::new();
    let Ok(doc) = waritsuke_texlike::parse(&src).unwrap().into_document(|f| fonts.load(f, Path::new("."))) else {
        return;
    };
    let mut engine = Engine::new();
    engine.set_formulas(TestFormulas);
    let l = engine.layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty());
    let dir = work_dir("formula");
    let xdv = waritsuke_xdv::write(&l, &mut Files::new(dir.join("fonts"), &dir)).unwrap();
    assert!(xdv.warnings.is_empty());
    let name = format!("{:032x}.otf", doc.settings.fonts.math.unwrap().id().value());
    assert!(contains(&xdv.bytes, &name) > 0);
}

/// 縦組の和文は縦書きのフォント（252 のフラグ 0x0100）で、回転を打ち消して書く。次の行と始まりの高さが同じ行は、
/// 終わりの二字を別の文字列にする。横組の字・縦中横は横書きのフォントのまま。
#[test]
fn vertical_fonts() {
    let Some(tate) =
        layout_in("tate", "\\noindent 一二三四五六七八九十一二三四五六七八九十壱弐参肆伍\\tatechuyoko{12}")
    else {
        return;
    };
    let dir = work_dir("vertical");
    let mut files = Files::new(dir.join("fonts"), &dir);
    let mut options = Options::default();
    options.poppler_text = false;
    let b = waritsuke_xdv::write_with(&tate, &mut files, &options).unwrap().bytes;
    // フォントの定義のフラグとパスの長さの前の、フォントの番号と字の大きさ（10 pt）。
    let defined = |b: &[u8], n: u8, flags: u16| {
        let mut d = vec![252, 0, 0, 0, n, 0, 10, 0, 0];
        d.extend_from_slice(&flags.to_be_bytes());
        b.windows(d.len()).any(|w| w == d)
    };
    assert!(defined(&b, 0, 0x0100), "和文は縦書き");
    assert!(defined(&b, 1, 0), "縦中横は横書き");
    assert_eq!(contains(&b, "pdf:btrans matrix 0 -1 1 0 0 0"), 3, "1 行目の二つと 2 行目");

    let yoko = layout("一二三").unwrap();
    let b = waritsuke_xdv::write(&yoko, &mut files).unwrap().bytes;
    assert!(defined(&b, 0, 0) && contains(&b, "pdf:btrans") == 0, "横組は変わらない");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `poppler_text` なら、poppler で縦組の行が原稿の順に取り出せる。横組のページは変わらない。
#[test]
fn poppler_text() {
    let mut without = Options::default();
    without.poppler_text = false;
    let Some(yoko) = layout("横組の字。") else { return };
    let dir = work_dir("poppler");
    let mut files = Files::new(dir.join("fonts"), &dir);
    let plain = waritsuke_xdv::write(&yoko, &mut files).unwrap().bytes;
    assert_eq!(waritsuke_xdv::write_with(&yoko, &mut files, &without).unwrap().bytes, plain);

    let has = |cmd: &str| std::process::Command::new(cmd).arg("-v").output().is_ok();
    if !has("xdvipdfmx") || !has("pdftotext") {
        return;
    }
    let body = "\\noindent 吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも\\ruby{薄暗}{うすぐら}い所で\\tatechuyoko{12}回。";
    let tate = layout_in("tate", body).unwrap();
    let xdv = waritsuke_xdv::write(&tate, &mut files).unwrap();
    let (xdv_path, pdf_path) = (dir.join("doc.xdv"), dir.join("doc.pdf"));
    std::fs::write(&xdv_path, &xdv.bytes).unwrap();
    let out = std::process::Command::new("xdvipdfmx").arg("-o").arg(&pdf_path).arg(&xdv_path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = std::process::Command::new("pdftotext").arg(&pdf_path).arg("-").output().unwrap();
    let text: String = String::from_utf8_lossy(&text.stdout).split_whitespace().collect();
    assert_eq!(
        text,
        "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗うすぐらい所で12回。"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// PDF の開き方と送る方向。指定がなければ書かない。
#[test]
fn document_view() {
    let Some(layout) = layout("一\n\n\\newpage\n二") else { return };
    let dir = work_dir("view");
    let mut files = Files::new(dir.join("fonts"), &dir);
    let b = waritsuke_xdv::write(&layout, &mut files).unwrap().bytes;
    assert_eq!(contains(&b, "pdf:docview"), 0);

    let mut options = Options::default();
    options.direction = Some(PageDirection::RightToLeft);
    options.page_layout = Some(PageLayout::Spread { cover: true });
    options.page_mode = Some(PageMode::FullScreen);
    // ページ数を超えた番号は最後のページ。
    options.open = Some(Open { page: 9, zoom: Zoom::Percent(125) });
    let b = waritsuke_xdv::write_with(&layout, &mut files, &options).unwrap().bytes;
    let expected = "pdf:docview << /PageLayout /TwoPageRight /PageMode /FullScreen \
                    /ViewerPreferences << /Direction /R2L >> /OpenAction [@page2 /XYZ null null 1.25] >>";
    assert_eq!(contains(&b, expected), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
