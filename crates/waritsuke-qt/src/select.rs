//! プレビューの文字の選択：本文の字形を読む順に並べ、位置から字形を引き、選んだ範囲の文字列を作る。
//!
//! 字形の矩形は、表示リストが送り幅を持たないので近似する：正立の字は、字の大きさの正方形（和文の字面の枠。
//! 基準線の上 0.88、下 0.12）を、行の方向にだけ次の字形までの距離に縮める（欧文の字）。回転した字（縦組の
//! 欧文）は同じ枠を 90° 回したもの。選択の表示と、位置から字形を引くのに使うだけなので、近似で足りる。

use waritsuke_core::{DisplayItem, Page, Rotation, RunRole, Sp};

/// 和文の字面の枠の、基準線より上の割合（下は残り）。
const ASCENT: f64 = 0.88;

/// ページの本文の字形か数式一つ（読む順）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextGlyph {
    /// 字形のおよその矩形（pt、ページの左上から。x, y, 幅, 高さ）。
    pub rect: [f64; 4],
    /// [`Page::items`] の番号と、その並びの中の字形の番号（数式は 0）。
    pub item: usize,
    pub glyph: usize,
}

fn pt(sp: Sp) -> f64 {
    sp.0 as f64 / 65536.0
}

/// ページの本文（[`RunRole::Text`]）の字形と数式を、読む順（表示リストの順）に並べる。
pub fn text_glyphs(page: &Page) -> Vec<TextGlyph> {
    let mut out = Vec::new();
    for (item, it) in page.items.iter().enumerate() {
        if let DisplayItem::Formula(f) = it {
            let r = f.rect;
            out.push(TextGlyph { rect: [pt(r.x), pt(r.y), pt(r.width), pt(r.height)], item, glyph: 0 });
            continue;
        }
        let DisplayItem::Glyphs(run) = it else { continue };
        if run.role != RunRole::Text {
            continue;
        }
        let size = pt(run.size);
        let em = size * f64::from(run.x_scale.0) / 65536.0;
        let rotated = run.rotation == Rotation::Clockwise90;
        // 行の方向の位置（正立は x、回転は y）。
        let along = |k: usize| if rotated { pt(run.glyphs[k].y) } else { pt(run.glyphs[k].x) };
        let across = |k: usize| if rotated { pt(run.glyphs[k].x) } else { pt(run.glyphs[k].y) };
        for k in 0..run.glyphs.len() {
            // 次の字形が同じ行で、字の大きさの範囲の先にあれば、そこまでを字の幅とする。
            let advance = (k + 1 < run.glyphs.len())
                .then(|| along(k + 1) - along(k))
                .filter(|&d| d > 0.0 && d < em && (across(k + 1) - across(k)).abs() < size / 2.0)
                .unwrap_or(em);
            let (x, y) = (pt(run.glyphs[k].x), pt(run.glyphs[k].y));
            let rect = if rotated {
                [x - (1.0 - ASCENT) * size, y, size, advance]
            } else {
                [x, y - ASCENT * size, advance, size]
            };
            out.push(TextGlyph { rect, item, glyph: k });
        }
    }
    out
}

/// 位置（pt）に最も近い字形の番号（`glyphs` の中の）。矩形の中なら距離 0。字形がなければ `None`。
pub fn hit(glyphs: &[TextGlyph], x: f64, y: f64) -> Option<usize> {
    let distance = |g: &TextGlyph| {
        let [gx, gy, w, h] = g.rect;
        let dx = (gx - x).max(x - gx - w).max(0.0);
        let dy = (gy - y).max(y - gy - h).max(0.0);
        dx * dx + dy * dy
    };
    (0..glyphs.len()).min_by(|&a, &b| distance(&glyphs[a]).total_cmp(&distance(&glyphs[b])))
}

/// `from` から `to` まで（両端を含む。順は問わない）の字形の文字列。最初の字形の前の区切り（段落の始まり・
/// 強制改行の `'\n'`、語の間の `' '`）は除く。
pub fn text(page: &Page, glyphs: &[TextGlyph], from: usize, to: usize) -> String {
    let (a, b) = (from.min(to), from.max(to));
    let mut out = String::new();
    for (n, g) in glyphs.iter().enumerate().take(b + 1).skip(a) {
        match &page.items[g.item] {
            DisplayItem::Glyphs(run) => {
                let s = run.glyph_text(g.glyph);
                out.push_str(if n == a { s.trim_start_matches(['\n', ' ']) } else { s });
            }
            DisplayItem::Formula(f) => {
                if n != a
                    && let Some(c) = f.separator
                {
                    out.push(c);
                }
                out.push_str(if f.alt.is_empty() { &f.source } else { &f.alt });
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use waritsuke_core::{Engine, Mode};

    /// TeX Live のフォントで原稿を組む（フォントがなければ `None`）。
    fn layout(body: &str) -> Option<waritsuke_core::Layout> {
        let tl = "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public";
        let ja = std::env::var("WARITSUKE_TEST_JA_FONT")
            .unwrap_or_else(|_| format!("{tl}/haranoaji/HaranoAjiMincho-Regular.otf"));
        let latin = std::env::var("WARITSUKE_TEST_LATIN_FONT")
            .unwrap_or_else(|_| format!("{tl}/tex-gyre/texgyretermes-regular.otf"));
        if !std::path::Path::new(&ja).exists() || !std::path::Path::new(&latin).exists() {
            return None;
        }
        let src = format!(
            "---\ndirection = tate\nchars = 12\nbaselineskip = 18pt\nindent = 0zw\n\
             jafont = {ja}\nfont = {latin}\n---\n{body}\n"
        );
        let doc = waritsuke_texlike::parse(&src)
            .ok()?
            .into_document(|f| waritsuke_texlike::SystemFonts::new().load(f, std::path::Path::new(".")))
            .ok()?;
        Some(Engine::new().layout(&doc, Mode::Preview { focus: None }))
    }

    /// 選んだ範囲の文字列：ルビ・圏点を除き、段落の区切りは改行、語の間は空白。最初の字の前の区切りは除く。
    #[test]
    fn selected_text() {
        let Some(layout) = layout("吾輩は\\ruby{猫}{ねこ}\\kenten{です}。Web page\n\n次の段落") else {
            return;
        };
        let page = &layout.pages[0];
        let glyphs = text_glyphs(page);
        let all = text(page, &glyphs, 0, glyphs.len() - 1);
        assert_eq!(all, "吾輩は猫です。Web page\n次の段落");
        // 逆向きでも同じ。途中から選べば、その字から。
        assert_eq!(text(page, &glyphs, glyphs.len() - 1, 0), all);
        let next = glyphs.iter().rposition(|g| {
            let DisplayItem::Glyphs(r) = &page.items[g.item] else { return false };
            r.glyph_text(g.glyph).starts_with('\n')
        });
        let next = next.expect("段落の始まりの字");
        assert_eq!(text(page, &glyphs, next, glyphs.len() - 1), "次の段落");
    }

    /// 字の矩形の中の点からは、その字を引く。
    #[test]
    fn hit_inside() {
        let Some(layout) = layout("吾輩は猫である。Web page") else { return };
        let glyphs = text_glyphs(&layout.pages[0]);
        for (k, g) in glyphs.iter().enumerate() {
            let [x, y, w, h] = g.rect;
            assert!(w > 0.0 && h > 0.0);
            assert_eq!(hit(&glyphs, x + w / 2.0, y + h / 2.0), Some(k), "{k}");
        }
    }

    #[test]
    fn formula_selection() {
        for direction in ["tate", "yoko"] {
            let header = include_str!("../../../tests/fixtures/math-yoko.tex")
                .split_once("\\heading")
                .unwrap()
                .0
                .replace("direction = yoko", &format!("direction = {direction}"));
            let src = format!(
                r"{header}前\formula[mode=tex]{{\frac{{1}}{{2}}}}後

\formula[alt=根号]{{<math><msqrt><mn>2</mn></msqrt></math>}}と\formula{{<math><mi>x</mi></math>}}。"
            );
            let fonts = waritsuke_texlike::SystemFonts::new();
            let Ok(doc) =
                waritsuke_texlike::parse(&src).unwrap().into_document(|f| fonts.load(f, std::path::Path::new(".")))
            else {
                return;
            };
            let mut engine = Engine::new();
            engine.set_formulas(waritsuke_math::MathMl);
            let layout = engine.layout(&doc, Mode::Preview { focus: None });
            assert!(layout.diagnostics.is_empty(), "{:?}", layout.diagnostics);
            let page = &layout.pages[0];
            let glyphs = text_glyphs(page);
            assert_eq!(glyphs.len(), 7);
            assert_eq!(text(page, &glyphs, 1, 1), r"\frac{1}{2}");
            assert_eq!(text(page, &glyphs, 3, 3), "根号");
            assert_eq!(text(page, &glyphs, 6, 0), "前\\frac{1}{2}後\n根号と<math><mi>x</mi></math>。");
            let [x, y, w, h] = glyphs[1].rect;
            assert_eq!(hit(&glyphs, x + w / 2.0, y + h / 2.0), Some(1));
        }
    }
}
