//! 数式のフォントは `WARITSUKE_TEST_MATH_FONT`（既定は TeX Live の STIX Two Math）、MATH テーブルのないフォントは
//! `WARITSUKE_TEST_LATIN_FONT`（既定は TeX Live の TeX Gyre Termes）。なければ飛ばす。

use waritsuke_core::{FontData, FormulaContext, FormulaItem, FormulaLayout, FormulaProblem, Formulas, Sp};
use waritsuke_math::{Error, MathFont, MathMl};

fn font(var: &str, default: &str) -> Option<FontData> {
    let tl = "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public";
    let path = std::env::var(var).unwrap_or_else(|_| format!("{tl}/{default}"));
    Some(FontData::new(std::fs::read(path).ok()?))
}

fn math_font() -> Option<FontData> {
    font("WARITSUKE_TEST_MATH_FONT", "stix2-otf/STIXTwoMath-Regular.otf")
}

fn layout(data: &FontData, body: &str, size: Sp) -> FormulaLayout {
    MathFont::new(data).unwrap().layout(&format!("<math>{body}</math>"), size, false).unwrap()
}

/// 分数は、分子が基準線の上、分母が下で、間に線が一本ある。
#[test]
fn fraction() {
    let Some(data) = math_font() else { return };
    let l = layout(&data, "<mfrac><mi>a</mi><mi>b</mi></mfrac>", Sp(10 * Sp::PT.0));
    assert_eq!(l.problems, []);
    let ys: Vec<Sp> =
        l.items.iter().filter_map(|i| if let FormulaItem::Glyph { y, .. } = i { Some(*y) } else { None }).collect();
    let rules: Vec<_> =
        l.items.iter().filter_map(|i| if let FormulaItem::Rule { rect, .. } = i { Some(rect) } else { None }).collect();
    let ([num, den], [rule]) = (&ys[..], &rules[..]) else { panic!("{l:?}") };
    assert!(*num < rule.y && rule.y + rule.height < *den, "{l:?}");
    assert!(l.ascent > Sp::ZERO && l.descent > Sp::ZERO);
}

/// 長さは TeX の pt で返る：1in の空きは 72.27pt、字の幅は字の大きさに比例する。
#[test]
fn units() {
    let Some(data) = math_font() else { return };
    let near = |a: Sp, b: f64| assert!((a.0 as f64 - b).abs() <= 8.0, "{a:?} と {b}");
    let size = Sp(10 * Sp::PT.0);
    near(layout(&data, r#"<mspace width="72pt"/>"#, size).width, 72.27 * 65536.0);
    near(layout(&data, r#"<mspace width="2em"/>"#, size).width, 20.0 * 65536.0);
    let one = layout(&data, "<mn>1</mn>", size).width;
    near(layout(&data, "<mn>1</mn>", Sp(2 * size.0)).width, 2.0 * one.0 as f64);
}

/// フォントにない字を、どの要素の中にあっても知らせる。見えない演算子は知らせない。
#[test]
fn missing_glyphs() {
    let Some(data) = math_font() else { return };
    let body = "<msub><mi>x</mi><mtext>最大</mtext></msub><mo>\u{2061}</mo>\
                <mtable><mtr><mtd><mtext>それ以外</mtext></mtd></mtr></mtable>";
    let missing: Vec<char> = layout(&data, body, Sp::PT)
        .problems
        .iter()
        .map(|w| if let FormulaProblem::MissingGlyph(c) = w { *c } else { panic!("{w:?}") })
        .collect();
    let mut want: Vec<char> = "最大それ以外".chars().collect();
    want.sort();
    assert_eq!(missing, want);
}

#[test]
fn errors() {
    if let Some(latin) = font("WARITSUKE_TEST_LATIN_FONT", "tex-gyre/texgyretermes-regular.otf") {
        assert_eq!(MathFont::new(&latin).err(), Some(Error::NoMathTable));
    }
    assert!(matches!(MathFont::new(&FontData::new(vec![0; 16])).err(), Some(Error::Font(_))));
    let Some(data) = math_font() else { return };
    assert!(matches!(MathFont::new(&data).unwrap().layout("<math><mi>", Sp::PT, false), Err(Error::MathMl(_))));
}

#[test]
fn formula_display() {
    let Some(data) = math_font() else { return };
    let sum = r#"<math display="block"><munderover><mo>∑</mo><mi>i</mi><mi>n</mi></munderover></math>"#;
    let composer: &dyn Formulas = &MathMl;
    let ascent =
        |display| composer.layout(sum, &FormulaContext::new(Sp(10 * Sp::PT.0), display, &data)).unwrap().ascent;
    assert!(ascent(true) > ascent(false));
}
