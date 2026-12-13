//! 同行見出し・窓見出しの段落と、見出しの行の重ね方。

use super::*;

/// 同行見出しのブロックの番号ごとの、組む段落と、すぐ後ろの段落と一つにしたか。段落は、見出しの文字列（字の
/// 大きさを見出しの大きさにする）、本文の字の大きさの全角の空き、後ろの段落の要素の順で、後ろの段落の整形を使う。
///
/// 窓見出し（`cut_ins` にあるもの）の段落は、見出しの領域と本文との空きの幅の、回り込ませる外部オブジェクト
/// （鍵は空。表示リストを作るときに見出しの行に替える）、後ろの段落の要素の順で、先頭行の字下げは本文の字の
/// 大きさの二分。
pub fn run_in_paragraphs(doc: &Document, cut_ins: &HashMap<usize, CutIn>) -> HashMap<usize, (Paragraph, bool)> {
    let mut out = HashMap::new();
    for (bi, b) in doc.blocks.iter().enumerate() {
        let Block::Heading(h) = b else { continue };
        let next = match doc.blocks.get(bi + 1) {
            Some(Block::Paragraph(p)) => Some(p),
            _ => None,
        };
        if let Some(c) = cut_ins.get(&bi) {
            let source = h.paragraph.inlines.first().map_or(SourceSpan::default(), |i| i.source);
            let object = crate::InlineObject {
                object: crate::Object { alt: HeadingMark::text_of(&h.paragraph), ..crate::Object::default() },
                length: Length::Abs(c.width + c.body),
                lines: c.take as u32,
                wrap: crate::ObjectWrap::RunAround,
                descent: None,
            };
            let mut inlines = vec![crate::Inline::new(InlineKind::Object(object), source)];
            let mut style = next.map_or(h.paragraph.style, |p| p.style);
            if let Some(p) = next {
                inlines.extend(p.inlines.iter().cloned());
            }
            style.first_indent = Some(Length::Abs(c.body.half()));
            let tabs = next.map_or_else(Vec::new, |p| p.tabs.clone());
            out.insert(bi, (Paragraph { inlines, style, tabs, spans: Vec::new() }, next.is_some()));
            continue;
        }
        if h.form != HeadingForm::RunIn {
            continue;
        }
        let scale = Kind::Heading(h).scale();
        let mut inlines: Vec<crate::Inline> = h
            .paragraph
            .inlines
            .iter()
            .map(|i| {
                let mut i = i.clone();
                i.style.size = Scaled(((i64::from(i.style.size.0) * i64::from(scale.0)) >> 16) as i32);
                i
            })
            .collect();
        let tabs = next.map_or_else(|| h.paragraph.tabs.clone(), |p| p.tabs.clone());
        let style = match next {
            Some(p) => {
                let end = inlines
                    .last()
                    .map_or(SourceSpan::default(), |i| SourceSpan { start: i.source.end, end: i.source.end });
                inlines.push(crate::Inline::new(InlineKind::Kern(Length::Zw(Scaled::ONE)), end));
                inlines.extend(p.inlines.iter().cloned());
                p.style
            }
            None => h.paragraph.style,
        };
        out.insert(bi, (Paragraph { inlines, style, tabs, spans: Vec::new() }, next.is_some()));
    }
    out
}

/// 窓見出しの、組んだ見出しの行と領域。
pub struct CutIn {
    /// 見出しの段落（そろえは行頭、字下げなし）と、その中間表現・行。
    paragraph: Paragraph,
    para: Para,
    sets: Vec<SetLine>,
    /// 見出しの字の大きさ、本文の字の大きさ。
    size: Sp,
    body: Sp,
    /// 領域の字詰め方向の幅（本文の字の大きさの整数倍）と、取る本文の行数。
    width: Sp,
    take: usize,
}

impl CutIn {
    /// 見出しの段落（構造の節の元）。
    pub fn paragraph(&self) -> &Paragraph {
        &self.paragraph
    }

    /// 見出しの行を、領域（段 `column` の行送り方向の位置 `start` から）の中央に置く。`indent` は行頭からの位置。
    pub fn emit(
        &self,
        emit: &Emit<'_>,
        geometry: &Geometry<'_>,
        (page, column, start): (usize, usize, Sp),
        indent: Sp,
        items: &mut Vec<DisplayItem>,
    ) {
        let n = self.sets.len() as i64;
        let gap = Sp(self.size.0 / 4);
        let total = Sp(self.size.0 * n) + Sp(gap.0 * (n - 1));
        for (k, hs) in self.sets.iter().enumerate() {
            let off = (geometry.block_extent(self.take) - total).max(Sp::ZERO).half()
                + self.size.half()
                + Sp((self.size.0 + gap.0) * k as i64);
            let (o, ctr) = geometry.line_origin(page, column, start + off);
            emit.line(&self.para, &self.paragraph, hs, (o + indent, ctr), self.size, (page, &mut *items));
        }
    }
}

/// 窓見出しを組む（[`HeadingForm::CutIn`]）。
pub fn cut_in(h: &Heading, s: &Settings, faces: &Fonts<'_>, formulas: Option<&dyn crate::Formulas>) -> CutIn {
    let scale = Kind::Heading(h).scale();
    let mut paragraph = h.paragraph.clone();
    paragraph.style.align = crate::Align::Start;
    paragraph.style.first_indent = Some(Length::Abs(Sp::ZERO));
    let cx = Ctx {
        formulas,
        math: s.fonts.math.as_ref(),
        fonts: faces.view(),
        direction: s.direction,
        ja_size: s.ja_font_size().scale(scale),
        latin_size: s.font_size.scale(scale),
        rules: Rules { indent: Length::Abs(Sp::ZERO), ..s.rules },
        notes: &s.notes,
        numbers: &[],
        heading_punctuation: h.punctuation,
        role: crate::TextRole::Plain,
    };
    let para = para::build(&paragraph, &cx);
    let n = para.units.len();
    // 行数（指定がなければ JIS X 4051 の既定）と、行数分の字数の位置に最も近い改行できる位置。
    let chars = para.text.chars().filter(|c| !c.is_whitespace()).count();
    let by_chars = match chars {
        0..=6 => 1,
        7..=20 => 2,
        _ => 3,
    };
    let lines = h.cut_in_lines.map_or(by_chars, |l| l.max(1) as usize).min(n.max(1));
    let mut ends = Vec::new();
    for i in 1..lines {
        let target = (n * i + lines / 2) / lines;
        let lo = ends.last().map_or(0, |&e: &usize| e + 1);
        let found = (0..n)
            .flat_map(|d| [target.checked_sub(1 + d), Some(target - 1 + d)])
            .flatten()
            .find(|&k| k >= lo && k + 1 < n && para.seams[k].breakable);
        if let Some(k) = found {
            ends.push(k);
        }
    }
    if n > 0 {
        ends.push(n - 1);
    }
    let body = s.ja_font_size();
    let mut start = 0;
    let mut widest = Sp::ZERO;
    for &last in &ends {
        widest = widest.max(line::range_natural_width(&para, start, last));
        start = last + 1;
    }
    let width = Sp(((widest.0 + body.0 - 1) / body.0).max(1) * body.0);
    let sets = line::set_lines(&para, &ends, width);
    let take = h.lines.max(1) as usize;
    CutIn { paragraph, para, sets, size: cx.ja_size, body, width, take }
}

/// 見出しの行（`main` 行）と副題の行（`sub` 行）を行送りの方向に積んだときの、各行の中心の位置（積んだ全体の
/// 始まりから）と和文の字の大きさ、全体の大きさ。折り返した行の間は字の大きさの二分（または三分）、主見出しと副題の
/// 間は主見出しの字の大きさの二分（JLReq §4.1.6）。
/// `sub` は副題の行数と、主見出しとの間（`None` は主見出しの字の大きさの二分）。
pub fn heading_stack(s: &Settings, h: &Heading, main: usize, sub: Option<(usize, Option<Sp>)>) -> (Vec<(Sp, Sp)>, Sp) {
    let gap_of = |size: Sp| match s.rules.heading.line_gap {
        HeadingLineGap::Half => Sp(size.0 / 2),
        HeadingLineGap::Third => Sp(size.0 / 3),
    };
    let mut centers = Vec::new();
    let mut end = Sp::ZERO;
    let mut stack = |size: Sp, n: usize, before: Sp| {
        let gap = gap_of(size);
        let mut at = end + before;
        for j in 0..n.max(1) {
            if j > 0 {
                at += gap;
            }
            if j < n {
                centers.push((at + size.half(), size));
            }
            at += size;
        }
        end = at;
    };
    let size = s.ja_font_size().scale(Kind::Heading(h).scale());
    stack(size, main, Sp::ZERO);
    if let Some((n, gap)) = sub {
        stack(s.ja_font_size().scale(Kind::Subtitle(h).scale()), n, gap.unwrap_or(size.half()));
    }
    (centers, end)
}
