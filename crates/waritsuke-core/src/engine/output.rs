//! ページ（区画）に分けた要素の並びから、アンカー・表示リスト・ページを作る。

use super::emit::Emit;
use super::flow::{CaptionLines, FootArea, Row, Stacked, float_offset, line_lines, quote_leading};
use super::heading::heading_stack;
use super::sequence::{Kind, Sequence};
use super::*;

/// 並列注の一行：注の種類、置く位置、字の大きさ。
pub type ParallelLine = (NoteKind, crate::parallel::Line, Sp);

/// アンカーと名前の付いたブロックの外部オブジェクトの置かれたページ（同じ名前は最初のもの）。
pub fn anchors(cx: &Cx<'_>, rows: &[Row<'_>], placed: &[Placed], marks: &PageMarks<'_>) -> Vec<crate::AnchorPlace> {
    let geometry = cx.geometry;
    let mut anchors: Vec<crate::AnchorPlace> = Vec::new();
    let mut add = |name: &str, at: &Placed| {
        if !anchors.iter().any(|a| a.name == name) {
            anchors.push(crate::AnchorPlace {
                name: name.into(),
                page: at.page,
                folio: marks.folio(at.page),
                column: at.column,
                offset: at.start,
            });
        }
    };
    let in_lines = |i: usize, sets: &[&SetLine], at: &Placed, add: &mut dyn FnMut(&str, &Placed)| {
        let e = &cx.entries[i];
        for &(idx, u) in &e.para.anchors {
            if sets.iter().any(|set| (set.start..=set.last).contains(&u)) {
                match &e.source.paragraph.inlines[idx as usize].kind {
                    InlineKind::Anchor(name) => add(name, at),
                    InlineKind::PlaceRef(r) => add(&r.name, at),
                    _ => {}
                }
            }
        }
    };
    for (row, at) in rows.iter().zip(placed) {
        match row {
            Row::Line(i, set) => in_lines(*i, &[set], at, &mut add),
            Row::Lines(i, sets) => in_lines(*i, &sets.iter().collect::<Vec<_>>(), at, &mut add),
            Row::Heading { para, lines, sub } => {
                in_lines(*para, &lines.iter().collect::<Vec<_>>(), at, &mut add);
                if let Some((j, sub_lines)) = sub {
                    in_lines(*j, &sub_lines.iter().collect::<Vec<_>>(), at, &mut add);
                }
            }
            Row::Object(o, cap) => {
                let object_start = cap.as_ref().map_or(Sp::ZERO, |c| c.object_start);
                if let Some(name) = &o.object.name {
                    add(name, &Placed { start: at.start + object_start, ..*at });
                }
                if let Some(c) = cap {
                    let pitch = geometry.ja_size() + geometry.leading();
                    for (j, line) in c.lines.iter().enumerate() {
                        let line_at = Placed { start: at.start + c.caption_start + Sp(j as i64 * pitch.0), ..*at };
                        in_lines(c.para, &[line], &line_at, &mut add);
                    }
                }
            }
            Row::Table(part) => {
                for (i, set) in cx.tables[part.table].lines_of(part, cx.tables) {
                    in_lines(i, &[set], at, &mut add);
                }
            }
            Row::Blank | Row::Separator(_) => {}
        }
    }
    anchors
}

/// 並列注（§4.2.7）：種類ごとに、ページごとの合印の行の位置に揃えて置く。
pub fn parallel_lines(
    cx: &Cx<'_>,
    kinds: &[NoteKind],
    foot: &FootArea,
    of_piece: &[Vec<usize>],
    placed: &[Placed],
) -> Vec<ParallelLine> {
    kinds
        .iter()
        .flat_map(|&kind| {
            let (size, leading) = cx.note_metrics(kind);
            let mut marks: Vec<Vec<(usize, Sp)>> = Vec::new();
            for (ids, p) in of_piece.iter().zip(placed) {
                for &id in ids.iter().filter(|&&id| foot.kinds[id] == kind) {
                    marks.resize(marks.len().max(p.page + 1), Vec::new());
                    marks[p.page].push((id, p.start));
                }
            }
            let lines: Vec<usize> = foot.sets.iter().map(Vec::len).collect();
            let area = crate::parallel::Area { capacity: cx.geometry.capacity(), extent: size, leading };
            crate::parallel::place(&area, &marks, &lines).into_iter().map(move |l| (kind, l, size))
        })
        .collect()
}

/// ページごとの、使った行送り方向の長さ、要素がないか、ノンブルの数え方と置かないか、地の色。
pub struct PageMarks<'a> {
    pub count: usize,
    pub used: Vec<Sp>,
    /// 要素のないページ（改丁などで入れた白ページ）。
    pub blank: Vec<bool>,
    /// ノンブルを置かないページ（中扉と `Block::NoFolio`）：その要素の置かれたページ。
    pub folio_hidden: Vec<bool>,
    /// ノンブルの数え方と、それで数え始めるページ。ページなしのモードでは空。
    numberings: Vec<(crate::Numbering, usize)>,
    /// ページの地の色：変更の置かれたページから後ろ（同じページなら後の変更）。
    pub fill: Vec<Option<&'a crate::Fill>>,
}

impl<'a> PageMarks<'a> {
    pub fn new(
        cx: &Cx<'a>,
        stacked: &Stacked<'a>,
        paginated: &crate::page::Paginated,
        parallel: &[ParallelLine],
        foot_size: Sp,
    ) -> Self {
        let paged = matches!(cx.s.page.mode, crate::PageMode::Paged { .. });
        let (placed, pieces) = (&paginated.placed, stacked.flow.pieces());
        // 見開きの浮動体は、置いたページの次のページも使う。
        let spread_end = placed.iter().zip(pieces).filter_map(|(p, piece)| {
            piece.float.filter(|f| f.area == crate::FloatArea::Spread && paged).map(|_| p.page + 2)
        });
        let count = placed
            .iter()
            .chain(paginated.foot_lines.iter().map(|l| &l.at))
            .map(|p| p.page + 1)
            .chain(spread_end)
            .chain(parallel.iter().map(|(_, l, _)| l.page + 1))
            .max()
            .unwrap_or(0);
        let mut m = PageMarks {
            count,
            used: vec![Sp::ZERO; count],
            blank: vec![true; count],
            folio_hidden: vec![false; count],
            numberings: cx.geometry.paper().map_or(Vec::new(), |(_, _, p)| vec![(p.folio, 0); count]),
            fill: vec![cx.s.page.color.as_ref(); count],
        };
        for &(n, c) in &stacked.page_colors {
            if let Some(p) = m.page_of(placed, n) {
                m.fill[p..].fill(c);
            }
        }
        for &(n, numbering) in &stacked.folios {
            if let Some(p) = m.page_of(placed, n)
                && paged
            {
                m.numberings[p..].fill((numbering, p));
            }
        }
        for &n in &stacked.no_folio {
            if let Some(p) = m.page_of(placed, n) {
                m.folio_hidden[p] = true;
            }
        }
        for (piece, p) in pieces.iter().zip(placed) {
            m.used[p.page] = m.used[p.page].max(p.start + piece.extent);
            m.blank[p.page] = false;
            if paged && piece.float.is_some_and(|f| f.area == crate::FloatArea::Spread) {
                m.blank[p.page + 1] = false;
            }
        }
        for l in &paginated.foot_lines {
            m.used[l.at.page] = m.used[l.at.page].max(l.at.start + foot_size);
            m.blank[l.at.page] = false;
        }
        for (_, l, _) in parallel {
            m.blank[l.page] = false;
        }
        m
    }

    /// ページ `page`（0 始まり）のノンブル。
    pub fn folio(&self, page: usize) -> Option<crate::Folio> {
        let &(n, from) = self.numberings.get(page)?;
        Some(crate::Folio { number: n.number(page - from)?, style: n.style })
    }

    /// 要素 `n` の置かれたページ（要素の並びの終わりなら最後のページ）。
    pub fn page_of(&self, placed: &[Placed], n: usize) -> Option<usize> {
        placed.get(n).map(|p| p.page).or(self.count.checked_sub(1))
    }
}

/// 本文の表示リスト：ページごとの項目、名前の付いたインライン・ブロックの外部オブジェクトのページと箱（重ねて
/// 描くものの置き場所）、見出しの印。
pub struct Body<'a> {
    pub items: Vec<Vec<DisplayItem>>,
    pub named: HashMap<&'a str, (usize, Rect)>,
    pub headings: Vec<HeadingMark>,
    /// 段の末尾の注の領域（[`emit_notes`] が足す）。
    pub note_regions: Vec<Vec<(Region, Rect)>>,
    /// ページごとの、行番号を数える行（置いた順）：（段、段抜きか、行頭の位置、行の中心の位置）。
    pub numbered: Vec<Vec<(usize, bool, Sp, Sp)>>,
}

/// 図版と一緒に置くキャプションの行。`origin` は行頭、`first` は最初の行の中心。
fn emit_caption(
    cx: &Cx<'_>,
    emit: &Emit<'_>,
    c: &CaptionLines,
    origin: Sp,
    first: Sp,
    (page, items): (usize, &mut Vec<DisplayItem>),
) {
    let e = &cx.entries[c.para];
    let advance = if cx.s.direction == Direction::Yoko { emit.pitch } else { -emit.pitch };
    for (j, line) in c.lines.iter().enumerate() {
        emit.line(
            e.para,
            e.source.paragraph,
            line,
            (origin + e.indent, first + Sp(advance.0 * j as i64)),
            cx.s.ja_font_size(),
            (page, &mut *items),
        );
    }
}

/// 要素の行を、置かれた位置で表示リストにする。
pub fn emit_body<'a>(
    cx: &Cx<'a>,
    seq: &Sequence<'a>,
    stacked: &Stacked<'a>,
    placed: &[Placed],
    emit: &Emit<'_>,
    page_count: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Body<'a> {
    let (s, geometry) = (cx.s, cx.geometry);
    let specials = emit.specials.expect("本文には構造の節を付ける");
    let mut out = Body {
        items: (0..page_count).map(|_| Vec::new()).collect(),
        named: HashMap::new(),
        headings: Vec::new(),
        note_regions: vec![Vec::new(); page_count],
        numbered: vec![Vec::new(); page_count],
    };
    let nests = stacked.flow.nests();
    // 囲みの中の要素を段の先頭に置いたら、ページ組版で取った囲みの罫と空き（`frame_inset`）の分だけ下げる。
    let shift = |n: usize| {
        let first = n == 0 || (placed[n - 1].page, placed[n - 1].column) != (placed[n].page, placed[n].column);
        if first { stacked.flow.pieces()[n].frame_inset } else { Sp::ZERO }
    };
    frames(cx, stacked, placed, &shift, emit, &mut out.items);
    let rows = stacked.flow.rows().iter().zip(stacked.flow.pieces()).zip(placed);
    for (n, ((row, piece), &Placed { page: page_no, column, start })) in rows.enumerate() {
        let items = &mut out.items[page_no];
        let start = start + shift(n);
        // 引用の中の要素の、行長の始め・終わりからの下げ。
        let (indent, outdent) = nests[n].map_or((Sp::ZERO, Sp::ZERO), |x| (x.start, x.end));
        match row {
            Row::Blank => {}
            Row::Separator(sep) => {
                let Some(rule) = &sep.rule else { continue };
                let measure = if piece.span { geometry.span_measure() } else { geometry.measure() };
                let avail = (measure - indent - outdent).max(Sp::ZERO);
                let length = cx.resolve(sep.length).min(avail);
                let t = cx.resolve(rule.width);
                let rect = geometry.area(
                    page_no,
                    column,
                    start + (piece.extent - t).half(),
                    t,
                    indent + (avail - length).half(),
                    length,
                );
                emit.rule(rect, Some(&crate::Fill { color: rule.color.clone(), alpha: rule.alpha }), items);
            }
            Row::Table(part) => {
                // 前の部分と別の段・ページに置いた部分は、段の先頭でヘッダー行を繰り返す（ページ組版と同じ判断）。
                let split = !part.first
                    && n.checked_sub(1).is_some_and(|k| (placed[k].page, placed[k].column) != (page_no, column));
                let repeat = split && geometry.repeats_head(piece, page_no, column);
                let layout = &cx.tables[part.table];
                layout.emit(cx, &seq.tables, emit, part, piece, (page_no, column, start), (repeat, split), items);
            }
            Row::Object(o, cap)
                if piece.float.is_some_and(|f| f.area == crate::FloatArea::Spread) && geometry.paper().is_some() =>
            {
                let (paper_w, paper_h, _) = geometry.paper().expect("ページあり");
                // 見開きの左右のページと、左のページの座標での二ページの版面にわたる矩形。
                let pair = [page_no, page_no + 1];
                let left_of = |p: usize| geometry.place(p).is_some_and(|pl| pl.side == crate::PageSide::Left);
                let (left, right) = if left_of(pair[0]) { (pair[0], pair[1]) } else { (pair[1], pair[0]) };
                let area = geometry.spread_block().expect("ページあり");
                let block = match o.lines {
                    crate::BlockLines::Length(l) => cx.resolve(l),
                    crate::BlockLines::Lines(n) => geometry.block_extent(n.max(1) as usize),
                };
                let (w, h) = match s.direction {
                    Direction::Yoko => (o.length.map_or(area.width, |l| cx.resolve(l)), block),
                    Direction::Tate => (block, o.length.map_or(area.height, |l| cx.resolve(l))),
                };
                let (w, h) = (w.min(area.width), h.min(area.height));
                let mut rect = Rect {
                    x: area.x + (area.width - w).half(),
                    y: area.y + (area.height - h).half(),
                    width: w,
                    height: h,
                };
                let mut caption_origin = None;
                if let Some(c) = cap {
                    let offset = c.object_start + (cx.object_cell(o.lines) - block).half();
                    let half = s.ja_font_size().half();
                    match s.direction {
                        Direction::Yoko => {
                            let top = area.y + (area.height - piece.extent).half();
                            rect.y = top + offset;
                            caption_origin = Some((rect.x, top + c.caption_start + half));
                        }
                        Direction::Tate => {
                            let right = area.x + (area.width + piece.extent).half();
                            rect.x = right - offset - w;
                            caption_origin = Some((rect.y, right - c.caption_start - half));
                        }
                    }
                }
                if let Some(name) = &o.object.name {
                    out.named.entry(name.as_str()).or_insert((left.min(right), rect));
                }
                let paper = Rect { x: Sp::ZERO, y: Sp::ZERO, width: paper_w, height: paper_h };
                for (p, shift) in [(left, Sp::ZERO), (right, paper_w)] {
                    if let Some(items) = out.items.get_mut(p) {
                        items.push(DisplayItem::Object(crate::PlacedObject {
                            key: o.object.key.clone(),
                            alt: o.object.alt.clone(),
                            media: o.object.media.clone(),
                            rect: Rect { x: rect.x - shift, ..rect },
                            depth: 0,
                            clip: Some(paper),
                            special: specials.of_object(o),
                        }));
                        specials.object_fragment(o, p, Rect { x: rect.x - shift, ..rect });
                        if let (Some(c), Some((origin, center))) = (cap, caption_origin) {
                            let (origin, center) = match s.direction {
                                Direction::Yoko => (origin - shift, center),
                                Direction::Tate => (origin, center - shift),
                            };
                            emit_caption(cx, emit, c, origin, center, (page_no, items));
                        }
                    }
                }
            }
            Row::Object(o, cap) => {
                // 全面の浮動体は、段組でもすべての段にわたる。
                let measure = match piece.float {
                    Some(f) if matches!(f.area, crate::FloatArea::Page | crate::FloatArea::Spread) => {
                        geometry.span_measure()
                    }
                    _ => geometry.measure(),
                };
                // 引用の中の図版は、引用の字下げ・字上げの間に置く。
                let measure = measure - indent - outdent;
                let wrap = piece.float.filter(|f| f.wraps(s.direction));
                let default_length = if wrap.is_some() { measure.half() } else { measure };
                let mut length = o.length.map_or(default_length, |l| cx.resolve(l));
                if length > measure {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: o.object.source,
                        message: crate::Message::ObjectTooLong,
                    });
                    length = measure;
                }
                // 天地の浮動体の版面の辺からのずれ。要素（`piece.extent`）はずれの分を含むので、図版の行取りは
                // それを除いたもの。段の始まりの側にあるか（段の中央より前か）で、ずらす向きを決める。
                let (head_off, side_off) = float_offset(o, s, cx.latin_ex);
                let cell = cx.object_cell(o.lines);
                let at_start = start + piece.extent.half() <= geometry.capacity().half();
                let start = if at_start { start + head_off } else { start };
                let inline = match (wrap, o.align) {
                    // 回り込む浮動体は、行頭か行末の側に寄せる。
                    (Some(f), _) => {
                        if geometry.wrap_sides(&f, page_no, at_start).1 {
                            side_off
                        } else {
                            measure - length - side_off
                        }
                    }
                    (None, crate::Align::Center) => (measure - length).half(),
                    (None, crate::Align::End) => measure - length,
                    _ => Sp::ZERO,
                } + indent;
                if let Some(c) = cap {
                    let (origin, center) =
                        geometry.line_origin(page_no, column, start + c.caption_start + s.ja_font_size().half());
                    emit_caption(cx, emit, c, origin + inline, center, (page_no, items));
                }
                let start = start + cap.as_ref().map_or(Sp::ZERO, |c| c.object_start);
                // 長さで指定した行取りは、オブジェクトを行取りの中央に置く。
                let (start, extent) = match o.lines {
                    crate::BlockLines::Length(l) => {
                        let h = cx.resolve(l);
                        (start + (cell - h).half(), h)
                    }
                    crate::BlockLines::Lines(_) => (start, cell),
                };
                let rect = geometry.area(page_no, column, start, extent, inline, length);
                if let Some(name) = &o.object.name {
                    out.named.entry(name.as_str()).or_insert((page_no, rect));
                }
                items.push(DisplayItem::Object(crate::PlacedObject {
                    key: o.object.key.clone(),
                    alt: o.object.alt.clone(),
                    media: o.object.media.clone(),
                    rect,
                    depth: 0,
                    clip: None,
                    special: specials.of_object(o),
                }));
                specials.object_fragment(o, page_no, rect);
            }
            Row::Line(pi, _) | Row::Lines(pi, _) => {
                let e = &cx.entries[*pi];
                let (para, p) = (e.para, e.source.paragraph);
                // 字の行の中心の、要素の先頭からの位置。一行の要素は最後の行（前は、何行かを取る外部
                // オブジェクトの分）、回り込ませる行は先頭から順に。
                let size = s.ja_font_size().scale(e.source.kind.scale());
                let lines: Vec<(&SetLine, Sp)> = match row {
                    Row::Lines(_, sets) => sets
                        .iter()
                        .enumerate()
                        .map(|(j, set)| (set, geometry.block_extent(j + 1) - size.half()))
                        .collect(),
                    Row::Line(_, set) => {
                        let centered = line_lines(para, p, set, geometry).1;
                        vec![(set, if centered { piece.extent.half() } else { piece.extent - size.half() })]
                    }
                    _ => unreachable!("段落の行"),
                };
                // コードブロックの背景：行送りの全体（行と行間）を、行長いっぱいに塗る。
                let code_fill = match (e.source.kind, e.source.code) {
                    (Kind::Quote(q), Some(c)) => {
                        c.style.background.as_ref().map(|f| (f, size + quote_leading(q, s, geometry, cx.latin_ex)))
                    }
                    _ => None,
                };
                if let Some((fill, pitch)) = code_fill {
                    for &(_, at) in &lines {
                        let (origin, center) = geometry.line_origin(page_no, column, start + at);
                        // 引用の中のコードブロックは、引用の字下げ・字上げの間を塗る。
                        let (origin, measure) = (origin + indent, geometry.measure() - indent - outdent);
                        let rect = match s.direction {
                            Direction::Yoko => {
                                Rect { x: origin, y: center - pitch.half(), width: measure, height: pitch }
                            }
                            Direction::Tate => {
                                Rect { x: center - pitch.half(), y: origin, width: pitch, height: measure }
                            }
                        };
                        emit.block_fill(fill, rect, specials.of(p, 0), &mut *items);
                    }
                }
                for (set, at) in lines {
                    if set.start == 0
                        && let Some(h) = seq.run_in_marks.get(pi)
                    {
                        out.headings.push(HeadingMark {
                            page: page_no,
                            level: h.level,
                            text: HeadingMark::text_of(&h.paragraph),
                        });
                    }
                    let (origin, center) = geometry.line_origin(page_no, column, start + at);
                    if piece.float.is_none() {
                        out.numbered[page_no].push((column, piece.span, origin, center));
                    }
                    for (inline, rect) in
                        emit.line(para, p, set, (origin + e.indent, center), size, (page_no, &mut *items))
                    {
                        if let Some(c) = seq.cut_in_of.get(pi).filter(|_| inline == 0) {
                            // 窓見出しの領域：外部オブジェクトの代わりに、見出しの行を置く。
                            items
                                .retain(|i| !matches!(i, DisplayItem::Object(o) if o.rect == rect && o.key.is_empty()));
                            c.emit(emit, geometry, (page_no, column, start), e.indent + s.ja_font_size().half(), items);
                            continue;
                        }
                        if let InlineKind::Object(o) = &p.inlines[inline as usize].kind
                            && let Some(name) = &o.object.name
                        {
                            out.named.entry(name.as_str()).or_insert((page_no, rect));
                        }
                    }
                }
            }
            Row::Heading { para: pi, lines, sub } => {
                let Kind::Heading(h) = cx.entries[*pi].source.kind else { unreachable!("見出しの行の並び") };
                out.headings.push(HeadingMark {
                    page: page_no,
                    level: h.level,
                    text: HeadingMark::text_of(&h.paragraph),
                });
                // 行取りの領域の中央に、見出しの行（と副題の行）の全体の中央を合わせる。収まらなければ、行取りの
                // 始めにそろえ、後ろに重ねる（行取りは指定どおり）。
                let sub_gap = h.subtitle.as_ref().and_then(|t| t.gap).map(|l| cx.resolve(l));
                let (centers, extent) = heading_stack(s, h, lines.len(), sub.as_ref().map(|(_, l)| (l.len(), sub_gap)));
                // 指定があれば行取りの始めからその距離に、なければ中央に置く。
                let at = match h.offset.filter(|_| h.form == crate::HeadingForm::Block) {
                    Some(o) => start + cx.resolve(o) + extent.half(),
                    None => start + piece.extent.max(extent).half(),
                };
                let (origin, mid) = geometry.line_origin(page_no, column, at);
                let sign = if s.direction == Direction::Tate { -1 } else { 1 };
                let all =
                    lines.iter().map(|l| (*pi, l)).chain(sub.iter().flat_map(|(si, l)| l.iter().map(|l| (*si, l))));
                for ((k, set), (c, size)) in all.zip(centers) {
                    let center = Sp(mid.0 + sign * (c - extent.half()).0);
                    if piece.float.is_none() {
                        out.numbered[page_no].push((column, piece.span, origin, center));
                    }
                    let e = &cx.entries[k];
                    emit.line(
                        e.para,
                        e.source.paragraph,
                        set,
                        (origin + e.indent, center),
                        size,
                        (page_no, &mut *items),
                    );
                }
            }
        }
    }
    out
}

/// 囲み（[`crate::Frame`]）を、段・ページで分かれたそれぞれについて、背景と四辺の罫にする（中身より前に描く）。
/// 囲みの辺は、段の中の最初の要素の前と最後の要素の後ろに、その囲みと内側の囲みの罫と空きの分だけ離す。
fn frames(
    cx: &Cx<'_>,
    stacked: &Stacked<'_>,
    placed: &[Placed],
    shift: &dyn Fn(usize) -> Sp,
    emit: &Emit<'_>,
    items: &mut [Vec<DisplayItem>],
) {
    let geometry = cx.geometry;
    // 段ごとの囲みの部分：（ページ、段、囲み）→（囲み、始めの辺、終わりの辺、段抜きか）。現れた順。
    type Part<'f> = ((usize, usize, *const crate::Frame), (super::sequence::FrameBox<'f>, Sp, Sp, bool));
    let mut parts: Vec<Part<'_>> = Vec::new();
    for (n, (piece, nest)) in stacked.flow.pieces().iter().zip(stacked.flow.nests()).enumerate() {
        let Some(nest) = nest else { continue };
        let Placed { page, column, start } = placed[n];
        let top = start + shift(n);
        let bottom = top + piece.extent;
        for (k, f) in nest.frames.iter().enumerate() {
            let inset: Sp = nest.frames[k..].iter().map(|f| f.inset()).sum();
            let key = (page, column, f.frame as *const crate::Frame);
            match parts.iter_mut().find(|(k, _)| *k == key) {
                Some((_, (_, a, b, _))) => {
                    *a = (*a).min(top - inset);
                    *b = (*b).max(bottom + inset);
                }
                None => parts.push((key, (*f, top - inset, bottom + inset, piece.span))),
            }
        }
    }
    for ((page, column, _), (f, a, b, span)) in parts {
        let measure = if span { geometry.span_measure() } else { geometry.measure() };
        let rect = geometry.area(page, column, a, b - a, f.start, (measure - f.start - f.end).max(Sp::ZERO));
        let items = &mut items[page];
        if let Some(bg) = &f.frame.background {
            emit.fill(bg, rect, None, items);
        }
        let Some(rule) = &f.frame.rule else { continue };
        let t = f.rule;
        if t <= Sp::ZERO {
            continue;
        }
        let paint = crate::Fill { color: rule.color.clone(), alpha: rule.alpha };
        let Rect { x, y, width, height } = rect;
        for edge in [
            Rect { x, y, width, height: t },
            Rect { x, y: y + height - t, width, height: t },
            Rect { x, y, width: t, height },
            Rect { x: x + width - t, y, width: t, height },
        ] {
            emit.rule(edge, Some(&paint), items);
        }
    }
}

/// 行番号を置く（[`crate::LineNumbers`]）。`counted` は前のページまでに数えた行の数（ページごとに数え直すなら
/// 使わない）。
fn line_numbers(
    cx: &Cx<'_>,
    numbers: &crate::LineNumbers,
    lines: &[(usize, bool, Sp, Sp)],
    counted: &mut u32,
    canvas: &mut Canvas<'_>,
) {
    let geometry = cx.geometry;
    if numbers.per_page {
        *counted = 0;
    }
    let step = numbers.step.max(1);
    let gap = cx.resolve(numbers.gap);
    let columns = geometry.columns();
    for &(column, span, origin, center) in lines {
        *counted += 1;
        if !counted.is_multiple_of(step) {
            continue;
        }
        let text =
            canvas.typeset(&counted.to_string(), crate::TextStyle { direction: Direction::Yoko, size: numbers.size });
        let (len, thick) = (text.length(), text.thickness());
        let at = match cx.s.direction {
            Direction::Yoko => {
                // 二段以上の組の最後の段は右に、ほかは左に置く。
                let measure = if span { geometry.span_measure() } else { geometry.measure() };
                let right = !span && columns > 1 && column + 1 == columns;
                let x = if right { origin + measure + gap } else { origin - gap - len };
                (x, center - thick.half())
            }
            Direction::Tate => (center - len.half(), origin - gap - thick),
        };
        canvas.put(&text, at);
    }
}

/// 注の領域の表示リスト：脚注の区切りの罫（行長の 1/3、段の行頭に揃える）と脚注の行（本文の後ろ。文字の選択は
/// 表示リストの順）、並列注の行。罫から段の末尾までを、段の末尾の注の領域（`Region::Notes`）にする。
pub fn emit_notes(
    cx: &Cx<'_>,
    emit: &Emit<'_>,
    foot: &FootArea,
    rule: Sp,
    paginated: &crate::page::Paginated,
    parallel: &[ParallelLine],
    body: &mut Body<'_>,
) {
    let (s, geometry) = (cx.s, cx.geometry);
    let (items_of, note_regions) = (&mut body.items, &mut body.note_regions);
    for &Placed { page, column, start } in &paginated.foot_rules {
        let area = geometry.area(page, column, start, geometry.extent_of(page) - start, Sp::ZERO, geometry.measure());
        note_regions[page].push((Region::Notes(column as u32), area));
        let (x, y) = geometry.line_origin(page, column, start);
        let len = Sp(geometry.measure().0 / 3);
        let rect = match s.direction {
            Direction::Yoko => Rect { x, y, width: len, height: rule },
            Direction::Tate => Rect { x: y - rule, y: x, width: rule, height: len },
        };
        items_of[page].push(DisplayItem::Rule(crate::RuleItem::new(rect, None, None)));
    }
    let line =
        |pi: usize, set: &SetLine, (origin, center): (Sp, Sp), size, page: usize, items: &mut Vec<DisplayItem>| {
            let e = &cx.entries[pi];
            emit.line(e.para, e.source.paragraph, set, (origin + e.indent, center), size, (page, items));
        };
    for l in &paginated.foot_lines {
        let (pi, set) = match &foot.tight[l.note] {
            Some((i, kept, lines)) if paginated.tightened[l.note] && l.line >= *kept => (*i, &lines[l.line - kept]),
            _ => {
                let (i, set) = &foot.sets[l.note][l.line];
                (*i, set)
            }
        };
        let at = geometry.line_origin(l.at.page, l.at.column, l.at.start + foot.size.half());
        line(pi, set, at, foot.size, l.at.page, &mut items_of[l.at.page]);
    }
    for &(kind, l, size) in parallel {
        let (pi, set) = &foot.sets[l.note][l.line];
        let at = geometry.parallel_origin(kind, l.page, l.start + size.half());
        line(*pi, set, at, size, l.page, &mut items_of[l.page]);
    }
}

/// 重ねて描くものを描くページ（文書の順）。アンカーのオブジェクトがなければ診断を足す。
pub fn overlay_pages<'a>(
    stacked: &Stacked<'a>,
    named: &HashMap<&str, (usize, Rect)>,
    placed: &[Placed],
    marks: &PageMarks<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Vec<&'a crate::Overlay>> {
    let page_count = marks.count;
    let page_of = |n: usize| marks.page_of(placed, n);
    let mut overlays_of: Vec<Vec<&crate::Overlay>> = vec![Vec::new(); page_count];
    // 後ろの全ページに描くもの（描き始めるページ）。
    let mut repeating: Vec<(usize, &crate::Overlay)> = Vec::new();
    for &(n, o) in &stacked.overlays {
        let o = match o {
            Ok(o) => o,
            Err(name) => {
                finish_repeating(&mut repeating, &mut overlays_of, Some(name), page_of(n).unwrap_or(page_count));
                continue;
            }
        };
        let page = match &o.anchor {
            // その名前のオブジェクトがなければ、飾りが公開した領域（どのページにもあるとみなす）。
            crate::Anchor::Object(name) => named.get(name.as_str()).map(|&(p, _)| p).or_else(|| page_of(n)),
            _ => page_of(n),
        };
        match page {
            Some(p) if o.repeat && matches!(o.anchor, crate::Anchor::Region(_)) => {
                if let Some(name) = o.object.name.as_deref() {
                    finish_repeating(&mut repeating, &mut overlays_of, Some(name), p);
                }
                repeating.push((p, o));
            }
            Some(p) => overlays_of[p].push(o),
            None => diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Input,
                source: SourceSpan::default(),
                message: crate::Message::OverlayAnchorMissing { key: o.object.key.clone() },
            }),
        }
    }
    finish_repeating(&mut repeating, &mut overlays_of, None, page_count);
    overlays_of
}

/// ページを作る：本文の表示リストに、飾り（`decorate`。組み込みのノンブルも）と文書の重ねて描くもの
/// （`overlays_of`）を足し、重なりの順で深さを決める。
pub fn pages(
    cx: &Cx<'_>,
    emit: &Emit<'_>,
    body: Body<'_>,
    overlays_of: &[Vec<&crate::Overlay>],
    marks: &PageMarks<'_>,
    decorate: &dyn Decorate,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Page> {
    let (s, geometry) = (cx.s, cx.geometry);
    let colors = emit.colors.as_ref().expect("本文には色を付ける");
    // 本文の層の名前（インライン・ブロックの外部オブジェクトの名前。重なりの順で本文の層を指す）。
    let text_names: HashSet<&str> = body.named.keys().copied().collect();
    let mut pages = Vec::with_capacity(marks.count);
    // 行番号：前のページまでに数えた行。
    let mut counted = 0u32;
    for (page_no, (mut items, mut note_regions)) in body.items.into_iter().zip(body.note_regions).enumerate() {
        let mut decorations = Vec::new();
        let (width, height) = geometry.page_size(marks.used[page_no]);
        let (place, folio) = (geometry.place(page_no), marks.folio(page_no));
        let mut regions = geometry.regions(page_no);
        regions.append(&mut note_regions);
        let mut layers: Vec<(bool, usize, Option<String>, crate::Layer)> = Vec::new();
        if let (Some(place), Some(text_block), Some((pw, ph, pagination))) =
            (place, geometry.text_block(page_no), geometry.paper())
        {
            let mut canvas =
                Canvas::new(s, emit.fonts, cx.latin_ex, &mut decorations, Some((colors.palette, colors.custom)));
            let folios = canvas.folio_marks(
                marks.blank[page_no] || marks.folio_hidden[page_no],
                (page_no, folio),
                place,
                text_block,
                (geometry.ja_size(), geometry.leading()),
                pagination,
            );
            regions.extend(folios);
            let info = PageInfo {
                index: page_no,
                count: marks.count,
                place,
                folio,
                blank: marks.blank[page_no],
                folio_hidden: marks.folio_hidden[page_no],
                paper: (pw, ph),
                regions: &regions,
                direction: s.direction,
                ja_size: geometry.ja_size(),
                leading: geometry.leading(),
                headings: &body.headings,
            };
            if let Some(numbers) = &pagination.line_numbers {
                line_numbers(cx, numbers, &body.numbered[page_no], &mut counted, &mut canvas);
            }
            decorate.decorate(&info, &mut canvas);
            let (decor_layers, named_regions) = canvas.finish();
            layers.extend(decor_layers.into_iter().map(|(i, name, l)| (true, i, name, l)));
            regions.extend(named_regions.into_iter().map(|(n, r)| (Region::Named(n), r)));
        }
        // 文書の重ねて描くもの（本文の後ろに足す）。
        for o in &overlays_of[page_no] {
            let rect = match &o.anchor {
                crate::Anchor::Region(r) => regions.iter().find(|(k, _)| k == r).map(|(_, rect)| *rect),
                crate::Anchor::Object(name) => body.named.get(name.as_str()).map(|&(_, rect)| rect).or_else(|| {
                    regions.iter().find(|(k, _)| matches!(k, Region::Named(n) if n == name)).map(|(_, r)| *r)
                }),
            };
            let Some(rect) = rect else {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::Input,
                    source: SourceSpan::default(),
                    message: crate::Message::OverlayRegionMissing { key: o.object.key.clone() },
                });
                continue;
            };
            let len = |l| para::resolve_length(l, geometry.ja_size(), s.font_size, cx.latin_ex);
            let rect = match o.place.resolve(rect, &regions, len) {
                Ok(rect) => rect,
                Err(region) => {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: SourceSpan::default(),
                        message: crate::Message::OverlayPlaceRegionMissing { key: o.object.key.clone(), region },
                    });
                    continue;
                }
            };
            layers.push((false, items.len(), o.object.name.clone(), o.layer.clone()));
            items.push(DisplayItem::Object(crate::PlacedObject {
                key: o.object.key.clone(),
                alt: o.object.alt.clone(),
                media: o.object.media.clone(),
                rect,
                depth: 0,
                clip: None,
                special: None,
            }));
        }
        // 重なりの順：文書のもの、飾りのものの順に並べて深さを決める。
        layers.sort_by_key(|&(decor, ..)| decor);
        let nodes: Vec<crate::stack::Node<'_>> =
            layers.iter().map(|(_, _, name, layer)| crate::stack::Node { name: name.as_deref(), layer }).collect();
        let (depths, conflict) = crate::stack::depths(&nodes, |n| text_names.contains(n));
        if conflict {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Input,
                source: SourceSpan::default(),
                message: crate::Message::LayerOrderConflict { page: page_no },
            });
        }
        for ((decor, i, ..), depth) in layers.iter().zip(depths) {
            let list = if *decor { &mut decorations } else { &mut items };
            if let DisplayItem::Object(o) = &mut list[*i] {
                o.depth = depth;
            }
        }
        let color = marks.fill[page_no].map(|f| colors.palette.borrow_mut().fill(f, colors.custom));
        pages.push(Page { width, height, items, decorations, place, folio, regions, color });
    }
    pages
}

/// 後ろの全ページに描く重ねて描くもの（描き始めるページ、もの）のうち、名前が `name` のもの（`None` なら全部）
/// を、ページ `end` の前で終え、描くページの一覧に足す。
fn finish_repeating<'a>(
    repeating: &mut Vec<(usize, &'a crate::Overlay)>,
    overlays_of: &mut [Vec<&'a crate::Overlay>],
    name: Option<&str>,
    end: usize,
) {
    repeating.retain(|&(from, o)| {
        if name.is_some() && o.object.name.as_deref() != name {
            return true;
        }
        for list in &mut overlays_of[from.min(end)..end] {
            list.push(o);
        }
        false
    });
}
