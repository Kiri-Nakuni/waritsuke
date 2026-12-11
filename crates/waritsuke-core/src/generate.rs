//! 目次と索引：組む前に、文書の見出しと索引の項目から、目次・索引の位置に置くブロックを作る。
//!
//! 作り方は [`Generate`] で差し替えられる（マクロや外部のレイアウトで作り替えるため）。差し替えなければ
//! [`default_contents`]・[`default_index`] で作る。作ったブロックの中のページ番号は、アンカーの名前を指す
//! [`InlineKind::PageRef`]・[`InlineKind::PageList`] で書き、エンジンが組んだ結果から決めて組み直す。

use std::cmp::Ordering;

use crate::{
    Align, Block, Document, Heading, Inline, InlineKind, InlineStyle, LabelAlign, Leader, Length, PageRef, Paragraph,
    ParagraphStyle, Scaled, Settings, SourceSpan, Sp, TabAlign, TabStop,
};

/// 目次を置く位置（[`Block::Contents`]）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Contents {
    /// 載せる見出しの階層（1 から `depth` まで）。
    pub depth: u8,
    /// 見出しとページ番号の間のリーダー（`None` は空けるだけ）。
    pub leader: Option<Leader>,
    /// 階層ごとの字下げ（階層 1 が先頭）。足りない階層は、最後の値に 1zw ずつ足す。
    pub indents: Vec<Length>,
}

impl Default for Contents {
    /// 階層 3 まで、リーダーは「…」、字下げは 0・1zw・2zw。
    fn default() -> Contents {
        let zw = |k: i32| Length::Zw(Scaled(k * 65536));
        Contents { depth: 3, leader: Some(Leader::Char('…')), indents: vec![zw(0), zw(1), zw(2)] }
    }
}

impl Contents {
    /// 階層 `level` の字下げ。
    pub fn indent(&self, level: u8) -> Length {
        let k = usize::from(level.max(1)) - 1;
        match self.indents.get(k) {
            Some(&l) => l,
            None => match self.indents.last() {
                Some(&Length::Zw(Scaled(z))) => Length::Zw(Scaled(z + 65536 * (k + 1 - self.indents.len()) as i32)),
                Some(&l) => l,
                None => Length::Zw(Scaled(65536 * k as i32)),
            },
        }
    }
}

/// 索引を置く位置（[`Block::Index`]）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct IndexSpec {
    /// 読みの頭の字のまとまり（[`index_group`]）ごとに見出しを置くか。
    pub groups: bool,
    /// 欧文の項目を仮名の項目より前に置くか。
    pub latin_first: bool,
    /// 項目とページ番号の間の空き。
    pub gap: Length,
    /// ページ番号の区切りと、続くページの範囲の印。
    pub separator: String,
    pub range: String,
}

impl Default for IndexSpec {
    /// まとまりの見出しを置き、欧文は仮名の後ろ、空きは 1zw、区切りは「, 」、範囲は「–」。
    fn default() -> IndexSpec {
        IndexSpec {
            groups: true,
            latin_first: false,
            gap: Length::Zw(Scaled(65536)),
            separator: ", ".into(),
            range: "–".into(),
        }
    }
}

/// 索引の項目（[`InlineKind::IndexEntry`]）：置いた位置のページを、索引のページ番号にする。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct IndexEntry {
    /// 項目の階層（親の項目から順）。
    pub path: Vec<IndexTerm>,
}

/// 索引の項目の一つの階層。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct IndexTerm {
    /// 並べ替えに使う読み（仮名か欧文）。空なら表記を読みに使う。
    pub key: String,
    /// 組む表記。
    pub text: String,
}

impl IndexTerm {
    /// 並べ替えに使う読み（空なら表記）。
    pub fn reading(&self) -> &str {
        if self.key.is_empty() { &self.text } else { &self.key }
    }
}

/// ページ番号の並び（[`InlineKind::PageList`]）：アンカーの置かれたページを、重なりを除いて昇順に並べ、三つ以上
/// 続くページを範囲（`12–14`）にする。番号の字はノンブル（ノンブルのないページは先頭からの順）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct PageList {
    pub names: Vec<String>,
    pub separator: String,
    pub range: String,
    /// 入れる字。組版のエンジンが参照を解決して入れる（入力では `None`）。
    pub text: Option<String>,
}

/// 目次に載せる見出し一つ。
#[derive(Clone, Debug, PartialEq)]
pub struct ContentsEntry {
    pub level: u8,
    /// 見出しの中身。合印・アンカー・カウンタを進める印・索引の項目などを除き、カウンタは決めた字のまま。
    /// 強制改行は空白にする。
    pub inlines: Vec<Inline>,
    /// 見出しに置いたアンカーの名前（ページ参照に使う）。
    pub anchor: String,
}

/// 索引の項目一つ（書いた位置ごと）。
#[derive(Clone, Debug, PartialEq)]
pub struct IndexItem {
    pub entry: IndexEntry,
    /// 項目を書いた位置に置いたアンカーの名前。
    pub anchor: String,
}

/// 目次と索引の作り方。[`crate::Engine::set_generate`] で差し替える。どちらも既定の実装を持つので、片方だけ
/// 替えられる。作るのは、カウンタを決めた後、組む前の一度だけ。
pub trait Generate {
    /// 目次の位置に置くブロック。`entries` は文書の順。
    fn contents(&self, spec: &Contents, entries: &[ContentsEntry], settings: &Settings) -> Vec<Block> {
        default_contents(spec, entries, settings)
    }

    /// 索引の位置に置くブロック。`entries` は文書の順（並べ替えていない。[`index_order`] で並べ替えられる）。
    fn index(&self, spec: &IndexSpec, entries: &[IndexItem], settings: &Settings) -> Vec<Block> {
        default_index(spec, entries, settings)
    }
}

/// 既定の作り方だけを使う [`Generate`]。
pub(crate) struct Defaults;

impl Generate for Defaults {}

/// 既定の目次：見出しごとに一段落。見出しの書体（ファミリーと太さ）は外し、階層 1 だけ太字にする。階層の字下げで
/// 始め、二行目からはさらに 1zw 下げる。ページ番号は行末に右そろえの
/// タブで置き、前をリーダーで埋める（タブのある段落は伸ばさずに組む）。
pub fn default_contents(spec: &Contents, entries: &[ContentsEntry], settings: &Settings) -> Vec<Block> {
    let measure = Length::Abs(Sp(settings.ja_font_size().0 * i64::from(settings.page.chars_per_line)));
    let hang = Length::Zw(Scaled(65536));
    entries
        .iter()
        .filter(|e| e.level <= spec.depth)
        .map(|e| {
            // 見出しの書体（ファミリーと太さ）は外し、階層 1 だけ太字にする。
            let mut inlines = e.inlines.clone();
            for i in &mut inlines {
                i.style.family = String::new();
                i.style.weight = if e.level <= 1 { crate::FontWeight::BOLD } else { InlineStyle::default().weight };
            }
            inlines.push(Inline::new(InlineKind::Tab, SourceSpan::default()));
            let page = PageRef {
                name: e.anchor.clone(),
                width: Length::Zw(Scaled(2 * 65536)),
                align: LabelAlign::End,
                tcy: false,
                format: None,
                text: None,
            };
            inlines.push(Inline::new(InlineKind::PageRef(page), SourceSpan::default()));
            let style = ParagraphStyle {
                align: Align::Start,
                start_indent: add(spec.indent(e.level), hang),
                first_indent: Some(negate(hang)),
                ..ParagraphStyle::default()
            };
            let tabs = vec![TabStop { position: measure, align: TabAlign::End, leader: spec.leader.clone() }];
            Block::Paragraph(Paragraph { inlines, style, tabs, spans: Vec::new() })
        })
        .collect()
}

/// 既定の索引：読みの順（[`index_order`]）に、項目ごとに一段落。表記の後ろに `gap` の空きとページ番号を置く。
/// 下位の項目は 1zw ずつ下げ、二行目からはさらに 1zw 下げる。まとまりの見出しは太字の一行で、二つ目からは前に
/// 空き行を一行置く。
pub fn default_index(spec: &IndexSpec, entries: &[IndexItem], _settings: &Settings) -> Vec<Block> {
    let mut items: Vec<&IndexItem> = entries.iter().filter(|i| !i.entry.path.is_empty()).collect();
    items.sort_by(|a, b| path_order(&a.entry.path, &b.entry.path, spec.latin_first));
    let zw = |k: usize| Length::Zw(Scaled(65536 * k as i32));
    let mut out = Vec::new();
    let mut group: Option<String> = None;
    // 前の項目の階層（同じ親の項目を二度組まない）。
    let mut prev: &[crate::IndexTerm] = &[];
    let mut k = 0;
    while k < items.len() {
        let path = &items[k].entry.path;
        // 同じ項目（全部の階層が同じ）の位置をまとめる。
        let mut names = Vec::new();
        while k < items.len() && same_path(&items[k].entry.path, path) {
            names.push(items[k].anchor.clone());
            k += 1;
        }
        if spec.groups {
            let g = index_group(&path[0]);
            if group.as_ref() != Some(&g) {
                if group.is_some() {
                    out.push(Block::BlankLines(1));
                }
                let mut head = Inline::new(InlineKind::Text(g.clone()), SourceSpan::default());
                head.style = InlineStyle { weight: crate::FontWeight::BOLD, ..InlineStyle::default() };
                let style = ParagraphStyle { first_indent: Some(zw(0)), ..ParagraphStyle::default() };
                out.push(Block::Paragraph(Paragraph {
                    inlines: vec![head],
                    style,
                    tabs: Vec::new(),
                    spans: Vec::new(),
                }));
                group = Some(g);
                prev = &[];
            }
        }
        // 親の項目で、前の項目と違うもの（ページ番号のない段落）。
        let shared = prev.iter().zip(path.iter()).take_while(|(a, b)| a == b).count().min(path.len() - 1);
        for (depth, term) in path.iter().enumerate().skip(shared) {
            let last = depth + 1 == path.len();
            let mut inlines = vec![Inline::new(InlineKind::Text(term.text.clone()), SourceSpan::default())];
            if last {
                inlines.push(Inline::new(InlineKind::Kern(spec.gap), SourceSpan::default()));
                let list = PageList {
                    names: std::mem::take(&mut names),
                    separator: spec.separator.clone(),
                    range: spec.range.clone(),
                    text: None,
                };
                inlines.push(Inline::new(InlineKind::PageList(list), SourceSpan::default()));
            }
            let style = ParagraphStyle {
                align: Align::Start,
                start_indent: zw(depth + 1),
                first_indent: Some(negate(zw(1))),
                ..ParagraphStyle::default()
            };
            out.push(Block::Paragraph(Paragraph { inlines, style, tabs: Vec::new(), spans: Vec::new() }));
        }
        prev = path;
    }
    out
}

fn same_path(a: &[crate::IndexTerm], b: &[crate::IndexTerm]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.reading() == y.reading() && x.text == y.text)
}

/// 項目の階層の比べ方：上の階層から順に [`index_order`] で比べ、短い方（親）を前にする。
fn path_order(a: &[crate::IndexTerm], b: &[crate::IndexTerm], latin_first: bool) -> Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| index_order(x, y, latin_first))
        .find(|o| o.is_ne())
        .unwrap_or_else(|| a.len().cmp(&b.len()))
}

/// 読みの比べ方（JIS X 4061 を簡単にしたもの。処理系定義）。
///
/// - 字の種類：記号・数字、仮名、欧文の順（`latin_first` なら欧文を仮名の前）。種類は読みの最初の字で決める。
/// - 一段目：片仮名を平仮名に、小書きの仮名を並字に、濁音・半濁音を清音にそろえ、長音符「ー」を前の仮名の母音に
///   する。欧文は小文字にそろえる。
/// - 二段目：片仮名を平仮名にそろえただけの読み（清音・濁音・半濁音の順になる）。三段目：表記。
pub fn index_order(a: &crate::IndexTerm, b: &crate::IndexTerm, latin_first: bool) -> Ordering {
    let rank = |t: &crate::IndexTerm| match (kind(t.reading()), latin_first) {
        (Kind::Other, _) => 0,
        (Kind::Kana, false) | (Kind::Latin, true) => 1,
        _ => 2,
    };
    rank(a)
        .cmp(&rank(b))
        .then_with(|| fold(a.reading()).cmp(&fold(b.reading())))
        .then_with(|| hiragana(a.reading()).cmp(&hiragana(b.reading())))
        .then_with(|| a.text.cmp(&b.text))
}

/// 項目のまとまりの見出しの字：仮名は行の頭（あ・か・さ・た・な・は・ま・や・ら・わ）、欧文は大文字の頭文字、
/// ほかは「記号・数字」。
pub fn index_group(term: &crate::IndexTerm) -> String {
    let first = fold(term.reading()).chars().next();
    match (kind(term.reading()), first) {
        (Kind::Kana, Some(c)) => {
            const ROWS: [(char, char); 10] = [
                ('あ', 'お'),
                ('か', 'こ'),
                ('さ', 'そ'),
                ('た', 'と'),
                ('な', 'の'),
                ('は', 'ほ'),
                ('ま', 'も'),
                ('や', 'よ'),
                ('ら', 'ろ'),
                ('わ', 'ん'),
            ];
            ROWS.iter().find(|(a, z)| (*a..=*z).contains(&c)).map_or("記号・数字".into(), |(a, _)| a.to_string())
        }
        (Kind::Latin, Some(c)) => c.to_uppercase().collect(),
        _ => "記号・数字".into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Other,
    Kana,
    Latin,
}

fn kind(reading: &str) -> Kind {
    match fold(reading).chars().next() {
        Some(c) if ('\u{3041}'..='\u{3096}').contains(&c) => Kind::Kana,
        Some(c) if c.is_alphabetic() && !c.is_ascii_digit() && (c as u32) < 0x3000 => Kind::Latin,
        _ => Kind::Other,
    }
}

/// 片仮名を平仮名に、全角の英字を半角にそろえる。
fn hiragana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 一段目の比べ方の読み（[`index_order`]）。
fn fold(s: &str) -> String {
    const VOICED: &str = "がぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽゔ";
    const PLAIN: &str = "かきくけこさしすせそたちつてとはひふへほはひふへほう";
    const SMALL: &str = "ぁぃぅぇぉっゃゅょゎゕゖ";
    const LARGE: &str = "あいうえおつやゆよわかけ";
    // 並字の母音（長音符を母音にする）。
    const ROWS: &str =
        "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやいゆえよらりるれろわいうえを";
    let swap = |c: char, from: &str, to: &str| from.chars().position(|x| x == c).and_then(|k| to.chars().nth(k));
    let mut out = String::new();
    let mut last: Option<char> = None;
    for c in hiragana(s).chars() {
        let c = swap(c, VOICED, PLAIN).or_else(|| swap(c, SMALL, LARGE)).unwrap_or(c);
        let c = match c {
            'ー' => match last.and_then(|p| ROWS.chars().position(|x| x == p)) {
                Some(k) => "あいうえお".chars().nth(k % 5).unwrap_or(c),
                None => c,
            },
            _ => c.to_lowercase().next().unwrap_or(c),
        };
        out.push(c);
        last = Some(c);
    }
    out
}

fn add(a: Length, b: Length) -> Length {
    match (a, b) {
        (Length::Zw(x), Length::Zw(y)) => Length::Zw(Scaled(x.0 + y.0)),
        (Length::Abs(x), Length::Abs(y)) => Length::Abs(x + y),
        (Length::Zw(Scaled(0)), _) => b,
        _ => a,
    }
}

fn negate(a: Length) -> Length {
    match a {
        Length::Zw(Scaled(x)) => Length::Zw(Scaled(-x)),
        Length::Abs(x) => Length::Abs(Sp(-x.0)),
        other => other,
    }
}

/// 文書に目次か索引があるか（一番外のブロックだけを見る）。
pub(crate) fn needed(doc: &Document) -> bool {
    doc.blocks.iter().any(|b| matches!(b, Block::Contents(_) | Block::Index(_)))
}

/// 目次・索引のブロックを、`generate` で作ったブロックの並びに置き換える。目次があれば、載せる見出しの段落の
/// 末尾にアンカーを足す。索引があれば、索引の項目をアンカーに置き換える。
pub(crate) fn expand(doc: &mut Document, generate: &dyn Generate) {
    let has_contents = doc.blocks.iter().any(|b| matches!(b, Block::Contents(_)));
    let has_index = doc.blocks.iter().any(|b| matches!(b, Block::Index(_)));
    let mut contents = Vec::new();
    if has_contents {
        let mut add_entry = |h: &mut Heading| {
            if !h.contents {
                return;
            }
            let anchor = format!("\u{1}contents:{}", contents.len());
            contents.push(ContentsEntry {
                level: h.level,
                inlines: clean(&h.paragraph.inlines),
                anchor: anchor.clone(),
            });
            h.paragraph.inlines.push(Inline::new(InlineKind::Anchor(anchor), SourceSpan::default()));
        };
        for b in &mut doc.blocks {
            match b {
                Block::Heading(h) => add_entry(h),
                Block::TitlePage(t) => {
                    for item in &mut t.content {
                        if let crate::TitleItem::Heading(h) = item {
                            add_entry(h);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut index = Vec::new();
    if has_index {
        crate::engine::visit_inlines(doc, &mut |k, _| {
            if let InlineKind::IndexEntry(e) = k {
                let anchor = format!("\u{1}index:{}", index.len());
                index.push(IndexItem { entry: std::mem::take(e), anchor: anchor.clone() });
                *k = InlineKind::Anchor(anchor);
            }
        });
    }
    let settings = doc.settings.clone();
    let blocks = std::mem::take(&mut doc.blocks);
    // 元のブロックの番号から、置き換えた後の番号へ（ブロックの構造の節の範囲を直す）。
    let mut moved = Vec::with_capacity(blocks.len() + 1);
    for b in blocks {
        moved.push(doc.blocks.len());
        match b {
            Block::Contents(spec) => doc.blocks.extend(generate.contents(&spec, &contents, &settings)),
            Block::Index(spec) => doc.blocks.extend(generate.index(&spec, &index, &settings)),
            b => doc.blocks.push(b),
        }
    }
    moved.push(doc.blocks.len());
    for s in &mut doc.spans {
        s.range = moved[s.range.start]..moved[s.range.end];
    }
}

/// 目次に載せる見出しの中身：組版で何も置かない印と合印を除き、強制改行を空白にする。
fn clean(inlines: &[Inline]) -> Vec<Inline> {
    inlines
        .iter()
        .filter_map(|i| match &i.kind {
            InlineKind::Anchor(_)
            | InlineKind::Step { .. }
            | InlineKind::Note(_)
            | InlineKind::IndexEntry(_)
            | InlineKind::Reference(_)
            | InlineKind::ListLabel(_)
            | InlineKind::Fill
            | InlineKind::Tab => None,
            InlineKind::LineBreak => Some(Inline { kind: InlineKind::Space, ..i.clone() }),
            _ => Some(i.clone()),
        })
        .collect()
}
