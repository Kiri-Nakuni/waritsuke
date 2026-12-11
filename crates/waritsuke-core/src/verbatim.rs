//! 空白を残して組む段落（[`crate::Verbatim`]。コードの行）の箱：字（書記素）ごとの箱を、字間の空きなしに並べる。

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{Builder, Class, Gap, Para, Placement, RunRole, Unit};
use crate::Direction;
use crate::length::{Scaled, Sp};
use crate::shape::Flow;

impl Builder<'_> {
    /// 文字列を和文の部分と欧文の部分に分け、字（書記素）ごとの箱にする。合字は一つの箱。
    pub(super) fn verbatim_text(&mut self, text: &str, idx: u32, v: crate::Verbatim) {
        let mut start = 0;
        let mut latin = None;
        for (i, g) in text.grapheme_indices(true) {
            let is_latin = g.chars().next().is_some_and(|c| crate::jlreq::classify(c).is_western());
            if latin.is_some_and(|l| l != is_latin) {
                self.verbatim_run(&text[start..i], latin == Some(true), idx, v);
                start = i;
            }
            latin = Some(is_latin);
        }
        if start < text.len() {
            self.verbatim_run(&text[start..], latin == Some(true), idx, v);
        }
    }

    fn verbatim_run(&mut self, text: &str, latin: bool, idx: u32, v: crate::Verbatim) {
        let cx = self.cx;
        let (flow, how, size, sel, solid, script) = if latin {
            let how = match cx.direction {
                Direction::Yoko => Placement::Horizontal { baseline_size: cx.ja_size },
                Direction::Tate => Placement::Rotated,
            };
            (Flow::Horizontal, how, cx.latin_size, cx.fonts.latin_sel(), false, crate::Script::Latin)
        } else {
            (self.flow_ja(), self.ja_placement(cx.ja_size), cx.ja_size, cx.fonts.ja_sel(), true, crate::Script::Ja)
        };
        let shaped = cx.fonts.shape(text, flow, solid, sel);
        self.report_missing(&shaped, text, idx, script);
        let src = self.source(text, RunRole::Text);
        let target = if latin { None } else { v.ja_width.advance(self.column()) };
        // 箱の境：字形のクラスタの始まりになる字の境（合字の中の字の境は境にしない）。
        let starts: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .filter(|&i| shaped.iter().any(|g| g.cluster as usize == i))
            .collect();
        for (k, &s) in starts.iter().enumerate() {
            let e = starts.get(k + 1).copied().unwrap_or(text.len());
            let from = shaped.iter().position(|g| g.cluster as usize >= s).unwrap_or(shaped.len());
            let to = shaped.iter().position(|g| g.cluster as usize >= e).unwrap_or(shaped.len());
            let (glyphs, advance) = self.place(&shaped[from..to], size, (Sp::ZERO, Sp::ZERO), how, src);
            let width = match target {
                Some(t) => {
                    self.fit(glyphs.clone(), advance, t);
                    t
                }
                None => advance,
            };
            let unit = Unit { width, glyphs, inline: idx, hang: Sp::ZERO, warichu: None, split: None };
            self.push_atom(unit, Class::WESTERN, Class::WESTERN, size, None, false, (Sp::ZERO, Sp::ZERO));
            self.mark_chars(&text[s..e]);
            self.verbatim_soft.push(text[s..e].chars().all(char::is_whitespace));
        }
    }

    /// 欧文の一字の送り（欧文のフォントの空白の送り）。
    fn column(&self) -> Sp {
        let cx = self.cx;
        cx.fonts.advance(&cx.fonts.shape(" ", Flow::Horizontal, false, cx.fonts.latin_sel()), cx.latin_size)
    }

    /// 字形 `glyphs`（送り `advance`）を、送り `target` の箱に収める：広ければ行の方向に縮め、狭ければ中央に置く。
    fn fit(&mut self, glyphs: Range<u32>, advance: Sp, target: Sp) {
        let (scale, pad) = if advance > target {
            (Scaled((i128::from(target.0) * 65536 / i128::from(advance.0.max(1))) as i32), Sp::ZERO)
        } else {
            (Scaled::ONE, (target - advance).half())
        };
        let tate = self.cx.direction == Direction::Tate;
        for g in &mut self.glyphs[glyphs.start as usize..glyphs.end as usize] {
            if tate {
                g.y_scale = scale;
            } else {
                g.x_scale = scale;
            }
            g.inline = g.inline.scale(scale) + pad;
        }
    }
}

/// 組んだ段落を、空白を残して組む段落にする：字間の空きをすべて 0 にし、折り返すなら字の間のどこでも改行して
/// よいことにする。`soft` は箱ごとの、その後ろが空白の後ろ（先に選ぶ改行の位置）か。
pub(super) fn settle(para: &mut Para, soft: Vec<bool>, v: crate::Verbatim, first_indent: Sp) {
    let zero = Gap::default();
    para.seams.fill(super::Seam {
        mid: zero,
        before_end: zero,
        end: zero,
        head: zero,
        breakable: v.wrap,
        hyphen: false,
        forced: false,
        tabs: 0,
        disc: None,
        fill: false,
    });
    for u in &mut para.units {
        u.hang = Sp::ZERO;
    }
    para.start = Gap { glue: 0, kern: first_indent };
    para.finish = zero;
    para.align = crate::Align::Start;
    para.widow = Sp::ZERO;
    para.verbatim = Some(soft);
}
