//! 確定した行の字形・罫・線を表示リストに足す（[`Emit`]）。

use super::*;

/// 行 `set` に組む任意の改行位置の形：行頭の `post`（前の行がそこで改行したとき）と、行末の `pre`（この行が
/// そこで改行するとき）。`pre` か、元の部分（[`crate::DiscPart`]）、組んだ形。
pub fn line_discs<'a>(
    para: &'a Para,
    p: &'a Paragraph,
    set: &SetLine,
) -> impl Iterator<Item = (bool, &'a [crate::DiscPart], &'a crate::para::DiscSide)> {
    let at = move |k: usize, pre: bool| {
        let d = &para.discs[para.seams[k].disc? as usize];
        let InlineKind::Discretionary { pre: a, post: b, .. } = &p.inlines[para.units[k].inline as usize].kind else {
            return None;
        };
        Some(if pre { (true, a.as_slice(), &d.pre) } else { (false, b.as_slice(), &d.post) })
    };
    let head = set.start.checked_sub(1).and_then(|k| at(k, false));
    let end = (set.last + 1 < para.units.len()).then(|| at(set.last, true)).flatten();
    head.into_iter().chain(end)
}

/// 傍線・打ち消し線を引く区間：行の方向の始めと終わりと線の形。
struct LineSpan {
    from: Sp,
    to: Sp,
    style: crate::LineStyle,
    fill: Option<crate::Paint>,
    /// 縦組で回した欧文の傍線（字の下、つまり行の左に引く）。
    rotated: bool,
    /// 包む一番内側の構造の節。節の境で線を分ける。
    special: Option<u32>,
}

/// 行の字形を表示リストに足すのに要るもの。
pub(crate) struct Emit<'a> {
    /// 行の組方向（ページの飾りの字は、文書と違う向きに組むことがある）。
    pub direction: Direction,
    /// 続くダッシュの間を罫で埋めるか（[`Rules::connect_dashes`]）。
    pub connect_dashes: bool,
    pub fonts: &'a Fonts<'a>,
    /// 基本版面の行送り（何行かを取るインラインの外部オブジェクトの大きさ）。
    pub pitch: Sp,
    /// 色（書式の `fill`・`stroke`）を使うなら、色の表と、独自の色空間の言い換えと、線の太さの解決。`None` なら
    /// 色を付けない（ページの飾りの字）。
    pub colors: Option<EmitColors<'a>>,
    /// 構造の節（`None` なら付けない：ページの飾りの字）。
    pub specials: Option<&'a crate::special::SpecialPlan>,
}

/// 行の字形に色を付けるのに要るもの（[`Emit::colors`]）。
pub(crate) struct EmitColors<'a> {
    pub palette: &'a std::cell::RefCell<crate::color::Palette>,
    pub custom: Option<&'a crate::color::CustomColors>,
    /// 線の太さを本文の字の大きさで解決する。
    pub resolve: &'a dyn Fn(crate::Length) -> Sp,
}

impl<'a> Emit<'a> {
    /// 書式の字の塗りと輪郭の線。
    fn paints(&self, style: &crate::InlineStyle) -> (Option<crate::Paint>, Option<(crate::Paint, Sp)>) {
        let Some(c) = &self.colors else { return (None, None) };
        let mut palette = c.palette.borrow_mut();
        let fill = style.fill.as_ref().map(|f| palette.fill(f, c.custom));
        let stroke = style.stroke.as_ref().map(|s| palette.stroke(s, (c.resolve)(s.width), c.custom));
        (fill, stroke)
    }

    /// 左端の基準線から測った式の座標をページに移す。縦組では式全体を右に倒す。
    fn formula(&self, p: &Paragraph, f: &crate::Formula, bx: &para::FormulaBox, at: Sp, center: Sp) -> DisplayItem {
        let inline = &p.inlines[bx.inline as usize];
        let special = self.specials.and_then(|s| s.of(p, bx.inline));
        let font = self.fonts.math().expect("組んだ式にはフォントがある");
        let default = self.paints(&inline.style).0;
        let paint = |fill: &Option<crate::Fill>| self.paint(fill.as_ref()).or(default);
        let tate = self.direction == Direction::Tate;
        let rotation = if tate { Rotation::Clockwise90 } else { Rotation::Upright };
        let point =
            |x: Sp, y: Sp| if tate { (center - bx.baseline - y, at + x) } else { (at + x, center + bx.baseline + y) };
        let rect = |r: Rect| {
            let (x, y) = point(r.x, r.y);
            if tate { Rect { x: x - r.height, y, width: r.height, height: r.width } } else { Rect { x, y, ..r } }
        };
        let layout = &bx.layout;
        let mut items = Vec::new();
        for item in &layout.items {
            match item {
                crate::FormulaItem::Glyph { id, x, y, size, fill } => {
                    let fill = paint(fill);
                    let (x, y) = point(*x, *y);
                    let glyph = PositionedGlyph { id: u32::from(*id), x, y, cluster: 0 };
                    if let Some(DisplayItem::Glyphs(run)) = items.last_mut()
                        && run.size == *size
                        && run.fill == fill
                    {
                        run.glyphs.push(glyph);
                    } else {
                        items.push(DisplayItem::Glyphs(GlyphRun {
                            font,
                            size: *size,
                            rotation,
                            vertical: false,
                            x_scale: Scaled::ONE,
                            y_scale: Scaled::ONE,
                            glyphs: vec![glyph],
                            text: String::new(),
                            role: RunRole::Formula,
                            source: inline.source,
                            fill,
                            stroke: None,
                            special,
                        }));
                    }
                }
                crate::FormulaItem::Rule { rect: r, fill } => {
                    items.push(DisplayItem::Rule(crate::RuleItem::new(rect(*r), paint(fill), special)));
                }
            }
        }
        DisplayItem::Formula(crate::PlacedFormula {
            separator: bx.separator,
            rect: rect(Rect {
                x: Sp::ZERO,
                y: -layout.ascent,
                width: layout.width,
                height: layout.ascent + layout.descent,
            }),
            source: f.source.clone(),
            alt: f.alt.clone(),
            items,
            special,
        })
    }

    /// 行の中の構造の節の断片（節ごとに、行の中の範囲と、行の字の大きさの枠）を足す。節を包む節にも同じ範囲を足す。
    fn special_fragments(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        size: Sp,
        page: usize,
    ) {
        let Some(plan) = self.specials else { return };
        let mut extents: Vec<(u32, Sp, Sp)> = Vec::new();
        for (n, u) in para.units[set.start..=set.last].iter().enumerate() {
            let Some(id) = plan.of(p, u.inline) else { continue };
            let (from, to) = (set.positions[n], set.positions[n] + u.width);
            for a in plan.with_ancestors(id) {
                match extents.iter_mut().find(|e| e.0 == a) {
                    Some(e) => (e.1, e.2) = (e.1.min(from), e.2.max(to)),
                    None => extents.push((a, from, to)),
                }
            }
        }
        extents.sort_by_key(|e| e.0);
        for (id, from, to) in extents {
            let (a, len) = (origin + from, to - from);
            let rect = match self.direction {
                Direction::Yoko => Rect { x: a, y: center - size.half(), width: len, height: size },
                Direction::Tate => Rect { x: center - size.half(), y: a, width: size, height: len },
            };
            plan.add_fragment(id, page, rect);
        }
    }

    /// 行の組方向だけを `direction` にしたもの（表の中の、組方向の違うこま）。
    pub fn with_direction(&self, direction: Direction) -> Emit<'a> {
        Emit {
            direction,
            connect_dashes: self.connect_dashes,
            fonts: self.fonts,
            pitch: self.pitch,
            colors: self.colors.as_ref().map(|c| EmitColors {
                palette: c.palette,
                custom: c.custom,
                resolve: c.resolve,
            }),
            specials: self.specials,
        }
    }

    /// 塗り `fill` の色の表の番号（色を付けない、または `fill` がなければ `None`：不透明の黒）。
    fn paint(&self, fill: Option<&crate::Fill>) -> Option<crate::Paint> {
        let c = self.colors.as_ref()?;
        fill.map(|f| c.palette.borrow_mut().fill(f, c.custom))
    }

    /// 塗り `fill` の矩形（表のこまの背景）を足す。
    pub fn fill(&self, fill: &crate::Fill, rect: Rect, special: Option<u32>, items: &mut Vec<DisplayItem>) {
        if let Some(paint) = self.paint(Some(fill)) {
            items.push(DisplayItem::Rule(crate::RuleItem::new(rect, Some(paint), special)));
        }
    }

    /// 罫（塗り `fill`、`None` は黒）の矩形を足す。
    pub fn rule(&self, rect: Rect, fill: Option<&crate::Fill>, items: &mut Vec<DisplayItem>) {
        items.push(DisplayItem::Rule(crate::RuleItem::new(rect, self.paint(fill), None)));
    }

    /// 太さ `thickness` の線分（表の斜めの線）を足す。
    pub fn segment(
        &self,
        from: (Sp, Sp),
        to: (Sp, Sp),
        thickness: Sp,
        fill: Option<&crate::Fill>,
        special: Option<u32>,
        items: &mut Vec<DisplayItem>,
    ) {
        if thickness > Sp::ZERO {
            let mut line = crate::LineItem::new(from, to, thickness, self.paint(fill));
            line.special = special;
            items.push(DisplayItem::Line(line));
        }
    }

    /// ブロックの背景のベタ塗り（コードブロック）の矩形を足す。前に足した同じ塗りの矩形に行送りの方向で接して
    /// いれば、それを伸ばして一つにする。
    pub fn block_fill(&self, fill: &crate::Fill, rect: Rect, special: Option<u32>, items: &mut Vec<DisplayItem>) {
        let Some(c) = &self.colors else { return };
        let paint = c.palette.borrow_mut().fill(fill, c.custom);
        let joined = items.iter_mut().rev().find_map(|i| match i {
            DisplayItem::Rule(r) if r.fill == Some(paint) && r.special == special => match self.direction {
                Direction::Yoko
                    if r.rect.x == rect.x && r.rect.width == rect.width && r.rect.y + r.rect.height == rect.y =>
                {
                    Some(r)
                }
                Direction::Tate
                    if r.rect.y == rect.y && r.rect.height == rect.height && rect.x + rect.width == r.rect.x =>
                {
                    Some(r)
                }
                _ => None,
            },
            _ => None,
        });
        match joined {
            Some(r) => match self.direction {
                Direction::Yoko => r.rect.height += rect.height,
                Direction::Tate => {
                    r.rect.width += rect.width;
                    r.rect.x = rect.x;
                }
            },
            None => items.push(DisplayItem::Rule(crate::RuleItem::new(rect, Some(paint), special))),
        }
    }

    /// 行の背景のベタ塗り（[`crate::InlineStyle::background`]）を、字より前（下）に足す。
    fn backgrounds(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        size: Sp,
        items: &mut Vec<DisplayItem>,
    ) {
        let Some(c) = &self.colors else { return };
        let mut spans: Vec<(crate::Paint, Option<u32>, Sp, Sp)> = Vec::new();
        for (n, u) in para.units[set.start..=set.last].iter().enumerate() {
            let Some(bg) = &p.inlines[u.inline as usize].style.background else { continue };
            let paint = c.palette.borrow_mut().fill(bg, c.custom);
            let special = self.specials.and_then(|s| s.of(p, u.inline));
            let (from, to) = (set.positions[n], set.positions[n] + u.width);
            match spans.last_mut() {
                Some(l) if l.0 == paint && l.1 == special && l.3 >= from => l.3 = l.3.max(to),
                _ => spans.push((paint, special, from, to)),
            }
        }
        for (paint, special, from, to) in spans {
            let (a, len) = (origin + from, to - from);
            let rect = match self.direction {
                Direction::Yoko => Rect { x: a, y: center - size.half(), width: len, height: size },
                Direction::Tate => Rect { x: center - size.half(), y: a, width: size, height: len },
            };
            items.push(DisplayItem::Rule(crate::RuleItem::new(rect, Some(paint), special)));
        }
    }

    /// 行の傍線・打ち消し線（[`crate::InlineStyle::side_line`]・`strike`）を引く。続く要素が同じ線なら一本に
    /// つなぐ。太さは字の大きさの 1/20、波線の振幅は字の大きさの 1/20、一周期は字の大きさの 1/4。傍線は字の枠
    /// （横組は下、縦組は右。縦組で回した欧文は、字の下にあたる左）から字の大きさの 1/10 離す。
    fn text_lines(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        size: Sp,
        items: &mut Vec<DisplayItem>,
    ) {
        let spans = |pick: fn(&crate::InlineStyle) -> Option<crate::LineStyle>| {
            let mut out: Vec<LineSpan> = Vec::new();
            let mut open: Option<LineSpan> = None;
            for (n, u) in para.units[set.start..=set.last].iter().enumerate() {
                let (from, to) = (set.positions[n], set.positions[n] + u.width);
                let rotated = u.glyphs.clone().next().is_some_and(|gi| para.glyphs[gi as usize].rotated);
                let inline_style = &p.inlines[u.inline as usize].style;
                let fill = self.paints(inline_style).0;
                let special = self.specials.and_then(|s| s.of(p, u.inline));
                match (pick(inline_style), &mut open) {
                    (Some(style), Some(o))
                        if o.style == style && o.rotated == rotated && o.fill == fill && o.special == special =>
                    {
                        o.to = to
                    }
                    (Some(style), _) => out.extend(open.replace(LineSpan { from, to, style, fill, rotated, special })),
                    (None, _) => out.extend(open.take()),
                }
            }
            out.extend(open);
            out
        };
        let thick = Sp(size.0 / 20);
        let wave_half = Sp(size.0 / 20) + thick.half();
        // 行送りの方向の中心（横組は下へ、縦組は右へ正）。
        let side = size.half() + Sp(size.0 / 10) + wave_half;
        for (spans, offset) in [(spans(|s| s.side_line), side), (spans(|s| s.strike), Sp::ZERO)] {
            for l in spans {
                let offset = if l.rotated { -offset } else { offset };
                let half = match l.style {
                    crate::LineStyle::Wavy => wave_half,
                    _ => thick.half(),
                };
                let (a, len) = (origin + l.from, l.to - l.from);
                let rect = match self.direction {
                    Direction::Yoko => Rect { x: a, y: center + offset - half, width: len, height: half + half },
                    Direction::Tate => Rect { x: center + offset - half, y: a, width: half + half, height: len },
                };
                items.push(match l.style {
                    crate::LineStyle::Wavy => DisplayItem::Wave(crate::Wave {
                        rect,
                        thickness: thick,
                        wavelength: Sp(size.0 / 4),
                        stroke: l.fill,
                        special: l.special,
                    }),
                    _ => DisplayItem::Rule(crate::RuleItem::new(rect, l.fill, l.special)),
                });
            }
        }
    }

    /// タブのリーダー（[`crate::Leader`]）を置く。一単位の位置は、行頭からの一単位の倍数にそろえる。
    fn leaders(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        ja_size: Sp,
        items: &mut Vec<DisplayItem>,
    ) {
        let Some(tabs) = &para.tabs else { return };
        let at = |inline: Sp, block: Sp| match self.direction {
            Direction::Yoko => (inline, block),
            Direction::Tate => (block, inline),
        };
        for fill in &set.fills {
            let Some(leader) = &tabs.stops[fill.stop].leader else { continue };
            let unit = match leader {
                para::LeaderFill::Glyphs { advance, .. } => *advance,
                para::LeaderFill::Image { length, .. } => *length,
            };
            if unit <= Sp::ZERO {
                continue;
            }
            let mut k = Sp((fill.from.0 + unit.0 - 1).div_euclid(unit.0) * unit.0);
            match leader {
                para::LeaderFill::Glyphs { glyphs, inline, .. } => {
                    let Some(g0) = glyphs.clone().next().map(|gi| &para.glyphs[gi as usize]) else { continue };
                    let (paint, stroke) = self.paints(&p.inlines[*inline as usize].style);
                    let mut run = GlyphRun {
                        fill: paint,
                        stroke,
                        font: self.fonts.id(g0.face),
                        size: g0.size,
                        rotation: if g0.rotated { Rotation::Clockwise90 } else { Rotation::Upright },
                        vertical: g0.vertical,
                        x_scale: g0.x_scale,
                        y_scale: g0.y_scale,
                        glyphs: Vec::new(),
                        text: String::new(),
                        role: RunRole::Leader,
                        source: p.inlines[*inline as usize].source,
                        special: self.specials.and_then(|s| s.of(p, *inline)),
                    };
                    while k + unit <= fill.to {
                        for gi in glyphs.clone() {
                            let g = &para.glyphs[gi as usize];
                            let (a, b) = para.glyph_text[gi as usize];
                            let (x, y) = at(origin + k + g.inline, center + g.block);
                            let cluster = run.text.len() as u32;
                            run.text.push_str(&para.text[a as usize..b as usize]);
                            run.glyphs.push(PositionedGlyph { id: g.gid, x, y, cluster });
                        }
                        k += unit;
                    }
                    if !run.glyphs.is_empty() {
                        items.push(DisplayItem::Glyphs(run));
                    }
                }
                para::LeaderFill::Image { object, cut, .. } => {
                    let rect = |from: Sp, len: Sp| {
                        let (x, y) = at(origin + from, center - ja_size.half());
                        match self.direction {
                            Direction::Yoko => Rect { x, y, width: len, height: ja_size },
                            Direction::Tate => Rect { x, y, width: ja_size, height: len },
                        }
                    };
                    let mut put = |from: Sp, clip: Option<Sp>| {
                        items.push(DisplayItem::Object(crate::PlacedObject {
                            key: object.key.clone(),
                            alt: object.alt.clone(),
                            media: object.media.clone(),
                            rect: rect(from, unit),
                            depth: 0,
                            clip: clip.map(|c| rect(from, c)),
                            special: None,
                        }))
                    };
                    while k + unit <= fill.to {
                        put(k, None);
                        k += unit;
                    }
                    let rest = fill.to - k;
                    let c = cut.unwrap_or(rest);
                    if rest > Sp::ZERO && c > Sp::ZERO && rest >= c {
                        put(k, Some(c));
                    }
                }
            }
        }
    }

    /// 確定した行一つの字形と罫、インラインの外部オブジェクトを足し、置いた外部オブジェクト（インライン要素の
    /// 番号と矩形）を返す。`origin` は行頭の行の方向の位置、`center` は行の中心線、`ja_size` はその段落の和文の
    /// 字の大きさ（割注の組み直しと、外部オブジェクトの揃えに使う）。
    pub fn line(
        &self,
        para: &Para,
        p: &Paragraph,
        set: &SetLine,
        (origin, center): (Sp, Sp),
        ja_size: Sp,
        (page, items): (usize, &mut Vec<DisplayItem>),
    ) -> Vec<(u32, Rect)> {
        self.special_fragments(para, p, set, (origin, center), ja_size, page);
        self.backgrounds(para, p, set, (origin, center), ja_size, items);
        // 割注の字を、この行の中で二行に組み直す（字形ごとのずれ）。
        let mut shifts: std::collections::HashMap<u32, (Sp, Sp)> = std::collections::HashMap::new();
        shifts.extend(para::warichu_layout(para, set.start, set.last, &set.positions, self.direction, ja_size));
        // 熟語の中で改行した熟語ルビを、この行の部分だけで組み直す。
        for (gi, d) in para::split_shifts(para, set.start..=set.last, &set.positions) {
            shifts.entry(gi).or_default().0 += d;
        }
        // 行間の合印が行頭より前へはみ出すなら、合印の先頭を行頭に揃える（該当項目の末尾は越えてよい。
        // JLReq §4.2.3）。
        for (unit, start, glyphs) in &para.interlinear_marks {
            let Some(n) = (*unit as usize).checked_sub(set.start).filter(|&n| n < set.positions.len()) else {
                continue;
            };
            let over = set.positions[n] + *start;
            if over < Sp::ZERO {
                for gi in glyphs.clone() {
                    shifts.entry(gi).or_default().0 -= over;
                }
            }
        }
        // ハイフンで終わる行は、最後の箱の後ろにハイフンを置く。任意の改行位置で終わる行は、最後の箱の代わりに
        // `pre` を置き、任意の改行位置の後ろから始まる行は、最初の箱の前に `post` を置く。
        let end_seam = para.seams.get(set.last).filter(|_| set.last + 1 < para.units.len());
        let end_disc = end_seam.and_then(|s| s.disc).map(|d| &para.discs[d as usize]);
        let hyphenated = end_seam.is_some_and(|s| s.hyphen && s.disc.is_none());
        let tail = hyphenated.then(|| {
            let u = &para.units[set.last];
            (set.positions[set.last - set.start] + u.width, u.inline, para.hyphen_glyphs.clone(), false)
        });
        let head_disc = set.start.checked_sub(1).and_then(|k| para.seams[k].disc).map(|d| &para.discs[d as usize]);
        let head = head_disc.map(|d| {
            let u = &para.units[set.start];
            (set.positions[0] - d.post.width, u.inline, d.post.glyphs.clone(), false)
        });
        let boxes = head
            .into_iter()
            .chain(para.units[set.start..=set.last].iter().enumerate().map(|(n, u)| {
                let glyphs = match end_disc {
                    Some(d) if set.start + n == set.last => d.pre.glyphs.clone(),
                    _ => u.glyphs.clone(),
                };
                (set.positions[n], u.inline, glyphs, true)
            }))
            .chain(tail);
        // 字形の並びは、行の中で、同じインライン要素の字形をまとめる。本文の並びは読む順を保つため、直前の
        // 本文の並びにだけ続ける。ルビ・圏点などは、同じ要素の開いている並びならどれに続けてもよい。
        let mut open: Vec<GlyphRun> = Vec::new();
        let mut last_text: Option<usize> = None;
        // 直前の本文の字がダッシュなら、その墨の枠（続くダッシュとの間を罫で埋めるため）。
        let mut dash: Option<[Sp; 4]> = None;
        let mut rules = Vec::new();
        for (pos, inline, glyph_range, is_unit) in boxes {
            // 式も本文と同じ読む順に置く。改行位置に補った字形には式を重ねない。
            if is_unit
                && let InlineKind::Formula(f) = &p.inlines[inline as usize].kind
                && let Some(bx) = para.formulas.iter().find(|bx| bx.inline == inline)
            {
                items.extend(open.drain(..).map(DisplayItem::Glyphs));
                last_text = None;
                dash = None;
                items.push(self.formula(p, f, bx, origin + pos, center));
                continue;
            }
            let source = p.inlines[inline as usize].source;
            let (fill, stroke) = self.paints(&p.inlines[inline as usize].style);
            let special = self.specials.and_then(|s| s.of(p, inline));
            for gi in glyph_range {
                let g = &para.glyphs[gi as usize];
                let (shift_inline, shift_block) = shifts.get(&gi).copied().unwrap_or_default();
                let font = self.fonts.id(g.face);
                let rotation = if g.rotated { Rotation::Clockwise90 } else { Rotation::Upright };
                let inline = origin + pos + g.inline + shift_inline;
                let block = center + g.block + shift_block;
                let (x, y) = match self.direction {
                    Direction::Yoko => (inline, block),
                    Direction::Tate => (block, inline),
                };
                let fits = |r: &GlyphRun| {
                    r.font == font
                        && r.size == g.size
                        && r.rotation == rotation
                        && r.vertical == g.vertical
                        && r.x_scale == g.x_scale
                        && r.y_scale == g.y_scale
                        && r.role == g.role
                        && r.source == source
                        && r.fill == fill
                        && r.stroke == stroke
                        && r.special == special
                };
                let found = if g.role == RunRole::Text {
                    last_text.filter(|&k| fits(&open[k]))
                } else {
                    open.iter().rposition(fits)
                };
                let k = found.unwrap_or_else(|| {
                    open.push(GlyphRun {
                        font,
                        size: g.size,
                        rotation,
                        vertical: g.vertical,
                        x_scale: g.x_scale,
                        y_scale: g.y_scale,
                        glyphs: Vec::new(),
                        text: String::new(),
                        role: g.role,
                        source,
                        fill,
                        stroke,
                        special,
                    });
                    open.len() - 1
                });
                if g.role == RunRole::Text {
                    last_text = Some(k);
                }
                let r = &mut open[k];
                let (a, b) = para.glyph_text[gi as usize];
                if g.role == RunRole::Text && a < b {
                    let ink = (self.connect_dashes && is_dash(&para.text[a as usize..b as usize]))
                        .then(|| self.fonts.face(g.face).ink_box(g.gid))
                        .flatten()
                        .map(|(bx, by, w, h)| {
                            let face = self.fonts.face(g.face);
                            let sp = |v| face.to_sp(v, g.size);
                            // 字面の枠（フォントの座標は上が正、h は負）。回した字（縦組の欧文の向き）は、
                            // 字の x がページの下へ、字の上がページの右へ向く。
                            if g.rotated {
                                [x + sp(by + h), y + sp(bx), x + sp(by), y + sp(bx + w)]
                            } else {
                                [x + sp(bx), y - sp(by), x + sp(bx + w), y - sp(by + h)]
                            }
                        });
                    if let (Some(prev), Some(cur)) = (dash, ink) {
                        rules.extend(dash_join(prev, cur, self.direction, g.size).map(|r| (r, fill, special)));
                    }
                    dash = ink;
                }
                // 文字列のない字形（同じクラスタの二つ目以降）は、前の字形と同じクラスタ。
                let cluster = match r.glyphs.last() {
                    Some(prev) if a == b => prev.cluster,
                    _ => r.text.len() as u32,
                };
                r.text.push_str(&para.text[a as usize..b as usize]);
                r.glyphs.push(PositionedGlyph { id: g.gid, x, y, cluster });
            }
        }
        items.extend(open.into_iter().map(DisplayItem::Glyphs));
        items.extend(
            rules.into_iter().map(|(r, fill, special)| DisplayItem::Rule(crate::RuleItem::new(r, fill, special))),
        );
        self.text_lines(para, p, set, (origin, center), ja_size, items);
        self.leaders(para, p, set, (origin, center), ja_size, items);
        // インラインの外部オブジェクト：行の字の枠に揃え、`lines` 行分。行送りを広げるものは前の行の側へ、
        // 回り込ませるものは後ろの行の側へ取る。
        // 基準線に置くもの（`descent`）は、箱の後ろの端を基準線から深さだけ後ろに置く。
        let rect_of = |at: Sp, width: Sp, lines: u32, later: bool, descent: Option<Sp>| {
            let extent = Sp(self.pitch.0 * (i64::from(lines.max(1)) - 1)) + ja_size;
            // 箱の後ろの端の、行の中心線からの距離（行送りの方向）。
            let after = descent.map_or(ja_size.half(), |d| para.baseline + d);
            match (self.direction, later) {
                (Direction::Yoko, false) => Rect { x: at, y: center + after - extent, width, height: extent },
                (Direction::Yoko, true) => Rect { x: at, y: center - ja_size.half(), width, height: extent },
                (Direction::Tate, false) => Rect { x: center - after, y: at, width: extent, height: width },
                (Direction::Tate, true) => {
                    Rect { x: center + ja_size.half() - extent, y: at, width: extent, height: width }
                }
            }
        };
        let placed_object = |object: &crate::Object, rect, inline: u32| {
            DisplayItem::Object(crate::PlacedObject {
                key: object.key.clone(),
                alt: object.alt.clone(),
                media: object.media.clone(),
                rect,
                depth: 0,
                clip: None,
                special: self.specials.and_then(|s| s.of(p, inline)),
            })
        };
        let mut placed = Vec::new();
        for (n, u) in para.units[set.start..=set.last].iter().enumerate() {
            let (object, lines, later) = match &p.inlines[u.inline as usize].kind {
                InlineKind::Object(o) => (&o.object, o.lines, o.wrap == crate::ObjectWrap::RunAround),
                InlineKind::ListLabel(crate::ListLabel {
                    content: crate::LabelContent::Object { object, .. }, ..
                }) => (object, 1, false),
                _ => continue,
            };
            let descent = para.descents.iter().find(|d| d.0 == u.inline).map(|d| d.1);
            let rect = rect_of(origin + set.positions[n], u.width, lines, later, descent);
            items.push(placed_object(object, rect, u.inline));
            placed.push((u.inline, rect));
        }
        // 任意の改行位置の `pre`・`post` の外部オブジェクト：行頭の `post` は最初の箱の前、行末の `pre` は最後の
        // 箱の位置から。
        for (pre, parts, side) in line_discs(para, p, set) {
            let start = if pre { set.positions[set.last - set.start] } else { set.positions[0] - side.width };
            let inline = para.units[if pre { set.last } else { set.start - 1 }].inline;
            for o in &side.objects {
                let crate::DiscPart::Object(obj) = &parts[o.part] else { continue };
                let rect = rect_of(origin + start + o.offset, o.width, obj.lines, false, o.descent);
                items.push(placed_object(&obj.object, rect, inline));
                placed.push((inline, rect));
            }
        }
        // 振分けの外部オブジェクトの括弧：全体の長さで、中央を行の中心に。
        for (n, u) in para.units[set.start..=set.last].iter().enumerate() {
            let Some(f) = para.furiwake.iter().find(|f| f.inline == u.inline) else { continue };
            for (off, width, object) in &f.objects {
                let at = origin + set.positions[n] + *off;
                let low = center - f.extent.half();
                let rect = match self.direction {
                    Direction::Yoko => Rect { x: at, y: low, width: *width, height: f.extent },
                    Direction::Tate => Rect { x: low, y: at, width: f.extent, height: *width },
                };
                items.push(DisplayItem::Object(crate::PlacedObject {
                    key: object.key.clone(),
                    alt: object.alt.clone(),
                    media: object.media.clone(),
                    rect,
                    depth: 0,
                    clip: None,
                    special: self.specials.and_then(|s| s.of(p, u.inline)),
                }));
            }
        }
        placed
    }
}

/// 字形の文字列（前の区切りを除く）がダッシュ（U+2014・U+2015）か。
fn is_dash(text: &str) -> bool {
    matches!(text.trim_start_matches(['\n', ' ']), "\u{2014}" | "\u{2015}")
}

/// 続く二つのダッシュの墨の枠（x0, y0, x1, y1）の間を埋める罫。字の方向に並び、間が一字より狭く、行と直角の
/// 方向に重なるときだけ。
fn dash_join(prev: [Sp; 4], cur: [Sp; 4], direction: Direction, size: Sp) -> Option<Rect> {
    // 行の方向を x にして考える。
    let (p, c) = match direction {
        Direction::Yoko => (prev, cur),
        Direction::Tate => ([prev[1], prev[0], prev[3], prev[2]], [cur[1], cur[0], cur[3], cur[2]]),
    };
    let (from, to) = (p[2], c[0]);
    let (top, bottom) = (p[1].max(c[1]), p[3].min(c[3]));
    if to <= from || to - from >= size || bottom <= top {
        return None;
    }
    let (x, y, w, h) = (from, top, to - from, bottom - top);
    Some(match direction {
        Direction::Yoko => Rect { x, y, width: w, height: h },
        Direction::Tate => Rect { x: y, y: x, width: h, height: w },
    })
}
