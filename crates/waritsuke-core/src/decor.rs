//! ページの飾り：版面の外に置く柱・ノンブル・罫・（後の版で）画像など（JLReq §2.6）。
//!
//! 飾りは本文の組版が終わってから、ページごとに作る。組み込みのものはノンブル（[`crate::FolioMark`]）だけで、
//! それ以外は利用者の [`Decorate`] が [`PageInfo`] を見て [`Canvas`] に描く。左右のページで違うものを置く、
//! 片柱方式にする、見出しのページで柱を省く、などはすべて利用者の側で決める。

use crate::display::{DisplayItem, Folio, PagePlace, PageSide, Rect, Region};
use crate::doc::{Align, Inline, InlineKind, Layer, Object, Paragraph, ParagraphStyle, RubyKind, SourceSpan, TcyPart};
use crate::engine::Emit;
use crate::length::{Length, Scaled, Sp};
use crate::line;
use crate::para::{self, Ctx, Para};
use crate::settings::{Direction, FolioPosition, Pagination, Rules, Settings};
use crate::shape::Fonts;

/// ページの飾りを作るもの。[`crate::Engine::layout_with`] に渡す。
///
/// 同じページの情報には同じ飾りを返すこと（ページの [`crate::Page::fingerprint`] は飾りを含めて求めるので、
/// 結果が揺れると描き直しが増える）。`Fn(&PageInfo, &mut Canvas)` はこれを満たす。
pub trait Decorate {
    /// ページ一つの飾りを `canvas` に描く。組み込みのノンブルは描いた後で呼ばれる。
    fn decorate(&self, page: &PageInfo<'_>, canvas: &mut Canvas<'_>);
}

impl<F: Fn(&PageInfo<'_>, &mut Canvas<'_>)> Decorate for F {
    fn decorate(&self, page: &PageInfo<'_>, canvas: &mut Canvas<'_>) {
        self(page, canvas)
    }
}

/// 見出しの、柱のための記録。
pub(crate) struct HeadingMark {
    pub page: usize,
    pub level: u8,
    pub text: String,
}

impl HeadingMark {
    /// 見出しの文字列（ルビ・割注を除き、親文字・縦中横などの字をつないだもの）。
    pub fn text_of(p: &Paragraph) -> String {
        let mut t = String::new();
        for i in &p.inlines {
            match &i.kind {
                InlineKind::Text(s) => t.push_str(s),
                InlineKind::Formula(f) => t.push_str(&f.alt),
                InlineKind::Counter(r) => t.push_str(r.text.as_deref().unwrap_or("??")),
                InlineKind::CounterRef(r) => t.push_str(r.text.as_deref().unwrap_or("??")),
                InlineKind::Ruby(r) => push_base(&mut t, &r.kind),
                InlineKind::Space | InlineKind::Fill => t.push(' '),
                InlineKind::TateChuYoko(parts) => {
                    for part in parts {
                        match part {
                            TcyPart::Text(s) => t.push_str(s),
                            TcyPart::Ruby(r) => push_base(&mut t, &r.kind),
                            TcyPart::Scripted(s) => t.push_str(&s.text()),
                        }
                    }
                }
                InlineKind::Emphasis { text, .. } | InlineKind::Jidori { text, .. } => t.push_str(text),
                InlineKind::Discretionary { nobreak, .. } => t.push_str(nobreak),
                InlineKind::Furiwake(f) => t.extend(f.items.iter().flatten().flatten().map(|p| p.text())),
                InlineKind::Scripted(s) => t.push_str(&s.text()),
                _ => {}
            }
        }
        t
    }
}

fn push_base(t: &mut String, kind: &RubyKind) {
    match kind {
        RubyKind::Group { base, .. } => t.push_str(base),
        RubyKind::Mono(pairs) | RubyKind::Jukugo(pairs) => t.extend(pairs.iter().map(|p| p.base.as_str())),
    }
}

/// 飾りを作るときに見られる、ページの情報。
pub struct PageInfo<'a> {
    pub(crate) index: usize,
    pub(crate) count: usize,
    pub(crate) place: PagePlace,
    pub(crate) folio: Option<Folio>,
    pub(crate) blank: bool,
    pub(crate) folio_hidden: bool,
    pub(crate) paper: (Sp, Sp),
    /// ページの領域（[`crate::Page::regions`] と同じもの）。
    pub(crate) regions: &'a [(Region, Rect)],
    pub(crate) direction: Direction,
    pub(crate) ja_size: Sp,
    pub(crate) leading: Sp,
    /// 文書の見出しの全体（文書の順）。
    pub(crate) headings: &'a [HeadingMark],
}

impl PageInfo<'_> {
    /// 文書の中の何番目のページか（0 始まり）。
    pub fn index(&self) -> usize {
        self.index
    }

    /// 文書のページの数。
    pub fn page_count(&self) -> usize {
        self.count
    }

    /// 本の中の位置と左右。
    pub fn place(&self) -> PagePlace {
        self.place
    }

    /// ページのノンブル（[`crate::Pagination::folio`]・[`crate::Block::Folio`] で数えたもの）。
    pub fn folio(&self) -> Option<Folio> {
        self.folio
    }

    /// 白ページ（改丁・偶数ページ起こしで入れた、本文のないページ）か。組み込みのノンブルは白ページには
    /// 置かない（JLReq §2.6.3）。柱も置かないのが普通。
    pub fn is_blank(&self) -> bool {
        self.blank
    }

    /// ノンブルを置かないと指定したページ（中扉・半扉、[`crate::Block::NoFolio`]）か。組み込みのノンブルは
    /// 置かない。柱をどうするかは飾りの側で決める。
    pub fn folio_hidden(&self) -> bool {
        self.folio_hidden
    }

    /// 紙の幅と高さ。
    pub fn paper(&self) -> (Sp, Sp) {
        self.paper
    }

    /// 基本版面の矩形（ページの座標）。柱・ノンブルの位置は、これとの相対で決める（JLReq §2.6.1）。
    pub fn text_block(&self) -> Rect {
        self.region(Region::TextBlock).expect("ページありのモードには版面がある")
    }

    /// ページの領域の矩形（[`crate::Page::region`] と同じ）。組み込みのノンブルの枠も入る。
    pub fn region(&self, r: Region) -> Option<Rect> {
        self.regions.iter().find(|(k, _)| *k == r).map(|(_, rect)| *rect)
    }

    /// 小口側の版面の端（左ページは版面の左端、右ページは右端）の x。
    pub fn fore_edge_x(&self) -> Sp {
        match self.place.side {
            PageSide::Left => self.text_block().x,
            PageSide::Right => self.text_block().x + self.text_block().width,
        }
    }

    /// 文書の組方向。
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// 基本版面の和文の字の大きさ。
    pub fn ja_size(&self) -> Sp {
        self.ja_size
    }

    /// 基本版面の行間。
    pub fn leading(&self) -> Sp {
        self.leading
    }

    /// 柱に掲げる、階層 `level` の見出しの文字列：このページで始まる階層 `level` の最初の見出し、なければ、
    /// 前のページまでで最後に始まった階層 `level` の見出し（その後に、より上の階層の見出しが始まっていれば
    /// `None`）。
    pub fn heading(&self, level: u8) -> Option<&str> {
        let upto = self.headings.partition_point(|h| h.page <= self.index);
        let before = self.headings[..upto].partition_point(|h| h.page < self.index);
        if let Some(h) = self.headings[before..upto].iter().find(|h| h.level == level) {
            return Some(&h.text);
        }
        let h = self.headings[..before].iter().rev().find(|h| h.level <= level)?;
        (h.level == level).then_some(h.text.as_str())
    }

    /// このページで始まる見出しの階層と文字列（文書の順）。見出しのページで柱を省くときなどに使う。
    pub fn headings_here(&self) -> impl Iterator<Item = (u8, &str)> {
        let upto = self.headings.partition_point(|h| h.page <= self.index);
        let before = self.headings[..upto].partition_point(|h| h.page < self.index);
        self.headings[before..upto].iter().map(|h| (h.level, h.text.as_str()))
    }
}

/// 飾りの字の組み方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextStyle {
    /// 組方向（文書と違ってよい。縦組の本の柱・ノンブルは横組にすることが多い）。
    pub direction: Direction,
    /// 字の大きさ（本文の字の大きさに対する比。和文・欧文とも。0 以下は本文と同じ）。
    pub size: Scaled,
}

/// 一行に組んだ飾りの文字列。[`Canvas::put`] で置く。
pub struct Text {
    para: Para,
    source: Paragraph,
    direction: Direction,
    ja_size: Sp,
    length: Sp,
}

impl Text {
    /// 字の方向の長さ。
    pub fn length(&self) -> Sp {
        self.length
    }

    /// 行送り方向の大きさ（和文の字の大きさ）。
    pub fn thickness(&self) -> Sp {
        self.ja_size
    }
}

/// 飾りが置いた外部オブジェクトの、`items` の中の番号と名前と重なりの指定。
pub(crate) type PlacedObject = (usize, Option<String>, Layer);

/// ページの飾りを描く先（[`crate::Page::decorations`]）。座標はページの座標（左上が原点、単位 sp）。
pub struct Canvas<'a> {
    s: &'a Settings,
    fonts: &'a Fonts<'a>,
    latin_ex: Sp,
    items: &'a mut Vec<DisplayItem>,
    /// 置いた外部オブジェクトの、`items` の中の番号と名前と重なりの指定（深さは後で決める）。
    layers: Vec<PlacedObject>,
    /// 名前を付けて公開した領域（[`Canvas::region`]）。
    regions: Vec<(String, Rect)>,
    /// 色の表と、独自の色空間の言い換え（色を付けるとき）。
    colors: Option<(&'a std::cell::RefCell<crate::color::Palette>, Option<&'a crate::color::CustomColors>)>,
}

impl<'a> Canvas<'a> {
    pub(crate) fn new(
        s: &'a Settings,
        fonts: &'a Fonts<'a>,
        latin_ex: Sp,
        items: &'a mut Vec<DisplayItem>,
        colors: Option<(&'a std::cell::RefCell<crate::color::Palette>, Option<&'a crate::color::CustomColors>)>,
    ) -> Canvas<'a> {
        Canvas { s, fonts, latin_ex, items, layers: Vec::new(), regions: Vec::new(), colors }
    }

    /// 塗り `fill` の色の表の番号（色を付けないなら `None`）。
    fn paint(&self, fill: Option<&crate::Fill>) -> Option<crate::Paint> {
        let (palette, custom) = self.colors?;
        fill.map(|f| palette.borrow_mut().fill(f, custom))
    }

    /// 置いた外部オブジェクトの、番号と名前と重なりの指定と、公開した領域。
    pub(crate) fn finish(self) -> (Vec<PlacedObject>, Vec<(String, Rect)>) {
        (self.layers, self.regions)
    }

    /// このページの領域 `rect` を、名前 `name` で公開する（柱を置いた場所など）。[`Region::Named`] として
    /// [`crate::Page::regions`] に入り、文書の重ねて描くもの（[`crate::Anchor`]・[`crate::Edge`]）から指せる。
    /// 同じ名前を二度公開すれば、後のもの。
    pub fn region(&mut self, name: &str, rect: Rect) {
        self.regions.retain(|(n, _)| n != name);
        self.regions.push((name.to_owned(), rect));
    }

    /// 外部オブジェクト（柱の画像など）を `rect` に置く。重なりの順は、そのページの文書の重ねて描くものの
    /// 後ろとして決める（[`Layer`]）。
    pub fn object(&mut self, object: &Object, rect: Rect, layer: Layer) {
        self.layers.push((self.items.len(), object.name.clone(), layer));
        self.items.push(DisplayItem::Object(crate::PlacedObject {
            key: object.key.clone(),
            alt: object.alt.clone(),
            media: object.media.clone(),
            rect,
            depth: 0,
            clip: None,
            special: None,
        }));
    }

    /// 表示の要素をそのまま足す。
    pub fn push(&mut self, item: DisplayItem) {
        self.items.push(item);
    }

    /// 塗りつぶした矩形（罫・下線など）を足す。
    pub fn rule(&mut self, rect: Rect) {
        let Rect { x, y, width, height } = rect;
        self.items.push(DisplayItem::Rule(crate::RuleItem::new(Rect { x, y, width, height }, None, None)));
    }

    /// 塗り `fill`（色と不透明度）の矩形を足す。
    pub fn rule_filled(&mut self, rect: Rect, fill: &crate::Fill) {
        let paint = self.paint(Some(fill));
        self.items.push(DisplayItem::Rule(crate::RuleItem::new(rect, paint, None)));
    }

    /// `from` から `to` への線分（斜めの線にも使う）を、太さ `width`（本文の字の大きさで解決する）と塗り `fill`
    /// （`None` は黒）で足す。
    pub fn line(&mut self, from: (Sp, Sp), to: (Sp, Sp), width: Length, fill: Option<&crate::Fill>) {
        let (thickness, stroke) = (self.resolve(width), self.paint(fill));
        self.items.push(DisplayItem::Line(crate::LineItem::new(from, to, thickness, stroke)));
    }

    /// 長さを、本文の字の大きさで解決する（`zw` は基本版面の和文の字の大きさ）。
    pub fn resolve(&self, l: Length) -> Sp {
        para::resolve_length(l, self.s.ja_font_size(), self.s.font_size, self.latin_ex)
    }

    /// 文字列を文書のフォントで一行に組む（行の調整はせず、禁則・字間の空きは本文と同じ規則）。改行は空白にする。
    pub fn typeset(&self, text: &str, style: TextStyle) -> Text {
        let scale = if style.size.0 > 0 { style.size } else { Scaled::ONE };
        let s = self.s;
        let cx = Ctx {
            formulas: None,
            math: s.fonts.math.as_ref(),
            fonts: self.fonts.view(),
            direction: style.direction,
            ja_size: s.ja_font_size().scale(scale),
            latin_size: s.font_size.scale(scale),
            rules: Rules { indent: Length::Abs(Sp::ZERO), hanging: false, ..s.rules },
            notes: &s.notes,
            numbers: &[],
            heading_punctuation: Default::default(),
            role: crate::TextRole::Plain,
        };
        let source = Paragraph {
            inlines: vec![Inline {
                kind: InlineKind::Text(text.replace('\n', " ")),
                source: SourceSpan::default(),
                style: Default::default(),
            }],
            tabs: Vec::new(),
            spans: Vec::new(),
            style: ParagraphStyle {
                align: Align::Start,
                first_indent: Some(Length::Abs(Sp::ZERO)),
                ..Default::default()
            },
        };
        let para = para::build(&source, &cx);
        let length = line::natural_width(&para);
        Text { para, source, direction: style.direction, ja_size: cx.ja_size, length }
    }

    /// 組んだ文字列を、字の枠の全体（字の方向に `length`、行送り方向に `thickness`）の左上の角が `(x, y)` に
    /// 来るように置く。
    pub fn put(&mut self, text: &Text, (x, y): (Sp, Sp)) {
        let n = text.para.units.len();
        if n == 0 {
            return;
        }
        let set = line::set_line(&text.para, 0, n - 1, text.length);
        let half = text.ja_size.half();
        let (origin, center) = match text.direction {
            Direction::Yoko => (x, y + half),
            Direction::Tate => (y, x + half),
        };
        let emit = Emit {
            direction: text.direction,
            connect_dashes: self.s.rules.connect_dashes,
            fonts: self.fonts,
            pitch: text.ja_size,
            colors: None,
            specials: None,
        };
        emit.line(&text.para, &text.source, &set, (origin, center), text.ja_size, (0, &mut *self.items));
    }

    /// 組み込みのノンブル（[`Pagination::folio_marks`]）を描き、それぞれの字の枠を返す。`hidden` なら描かない。
    /// `index` は文書の何番目のページか（0 始まり）、`folio` はそのページのノンブル。`(ja_size, leading)` は基本版面の
    /// 字の大きさと行間。
    pub(crate) fn folio_marks(
        &mut self,
        hidden: bool,
        (index, folio): (usize, Option<Folio>),
        place: PagePlace,
        b: Rect,
        (ja_size, leading): (Sp, Sp),
        p: &Pagination,
    ) -> Vec<(Region, Rect)> {
        let mut out = Vec::new();
        if hidden {
            return out;
        }
        let left = place.side == PageSide::Left;
        for (k, m) in p.folio_marks.iter().enumerate() {
            let folio = match m.numbering {
                Some(n) => n.number(index).map(|number| Folio { number, style: n.style }),
                None => folio,
            };
            let Some(folio) = folio else { continue };
            let label = format!("{}{}{}", m.prefix, folio.label(), m.suffix);
            let side = matches!(m.position, FolioPosition::ForeEdgeSideTop | FolioPosition::ForeEdgeSideBottom);
            let direction = if side { Direction::Tate } else { Direction::Yoko };
            let text = self.typeset(&label, TextStyle { direction, size: m.size });
            let (len, thick) = (text.length(), text.thickness());
            let indent = self.resolve(m.indent);
            let at = if side {
                let d = m.distance.map_or(leading, |l| self.resolve(l));
                let x = if left { b.x - d - thick } else { b.x + b.width + d };
                let y = match m.position {
                    FolioPosition::ForeEdgeSideTop => b.y + indent,
                    _ => b.y + b.height - indent - len,
                };
                (x, y)
            } else {
                let d = m.distance.map_or(ja_size, |l| self.resolve(l));
                let top = matches!(
                    m.position,
                    FolioPosition::ForeEdgeTop | FolioPosition::CenterTop | FolioPosition::GutterTop
                );
                let y = if top { b.y - d - thick } else { b.y + b.height + d };
                // 版面の左端・右端に揃える。小口は左ページの左、右ページの右。
                let (at_left, at_right) = (b.x + indent, b.x + b.width - indent - len);
                let x = match (m.position, left) {
                    (FolioPosition::CenterTop | FolioPosition::CenterBottom, _) => b.x + (b.width - len).half(),
                    (FolioPosition::ForeEdgeTop | FolioPosition::ForeEdgeBottom, true)
                    | (FolioPosition::GutterTop | FolioPosition::GutterBottom, false) => at_left,
                    _ => at_right,
                };
                (x, y)
            };
            self.put(&text, at);
            let (width, height) = if direction == Direction::Yoko { (len, thick) } else { (thick, len) };
            out.push((Region::Folio(k as u32), Rect { x: at.0, y: at.1, width, height }));
        }
        out
    }
}
