//! 組版のエンジン：文書を受け取り、段落ごとの結果をキャッシュしながら組む。
//!
//! 差分組版は、純粋な関数（段落の中間表現の構成、行分割）の結果のメモ化として作る。キャッシュの鍵は
//! 結果を決める引数をすべて含むので、キャッシュがあってもなくても結果は同じになる（要件 §3.6）。

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use xxhash_rust::xxh3::Xxh3;

use crate::decor::{Canvas, Decorate, HeadingMark, PageInfo};
use crate::display::{
    Diagnostic, DiagnosticKind, DisplayItem, GlyphRun, Layout, Page, PositionedGlyph, Rect, Region, Rotation, RunRole,
};
use crate::doc::{
    Block, Document, Heading, HeadingForm, HeadingSpan, InlineKind, NoteKind, PageBreak, Paragraph, Quote, SourceSpan,
};
use crate::font::FontId;
use crate::length::{Length, Scaled, Sp};
use crate::line::{self, Method, SetLine};
use crate::page::{Geometry, Mark, Piece, Placed, RefSpec};
use crate::para::{self, Ctx, Para};
use crate::settings::{Direction, HeadingLineGap, LineBreaking, Rules, Settings};
use crate::shape::{Face, Fonts};

/// 段落の並び `from`（インライン要素を順につないだもの。`Err` は元のない要素の数）の、要素ごとの元。
fn origins<'p>(from: &[Result<&'p Paragraph, usize>]) -> Vec<Option<(&'p Paragraph, usize)>> {
    from.iter()
        .flat_map(|f| match f {
            Ok(p) => (0..p.inlines.len()).map(|i| Some((*p, i))).collect::<Vec<_>>(),
            Err(n) => vec![None; *n],
        })
        .collect()
}

/// 組み方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// プレビュー：`focus` の段落（エディタのカーソルがある段落）は `Settings::focus_breaking`（既定は貪欲法）、
    /// それ以外は段落最適化で行分割する。`focus` は文書の段落の番号で、ブロックの順に、段落、見出しの文字列と
    /// 副題（[`crate::Heading::paragraphs`]）、引用の中の段落を一つずつ数える（同行見出しと一つにした段落は、
    /// 後ろの段落の番号）。
    /// ページ分割は先頭から詰める。
    Preview { focus: Option<usize> },
    /// コンパイル：文書全体最適化。本文の段落の行分割と、ページ・段への割り付けを一緒に決める（[`crate::compile`]
    /// の説明）。見出し・引用・注・中扉の中の段落・回り込ませる行・タブのある段落の行分割は段落最適化のまま。
    /// ページなしのモードでは段落最適化と同じ。
    ///
    /// プレビューよりずっと重い（文書の長さ・浮動体・参照の費用（[`crate::Reference`]）で時間とメモリが増える）。
    /// 孤立行・空き行・浮動体の位置に余程こだわるのでなければ勧めない。位置に依存する文言だけなら、プレビューの
    /// 組み直し（[`crate::Relayout`]、振動したら打ち切る `stop_on_cycle`）で足りることが多い。
    ///
    /// **v0.12.0 から非推奨。** 文書全体の行分割とページ分割を一度に決めるので、一か所の変更が文書全体の結果を
    /// 変えうる。差分の組み直しや、ブロックを畳む・開くといった動く表示とは両立しない。重さも文書の長さで増える。
    /// 今の版では外さないが、新しい機能（表、Markdown の方言など）はこの方式に合わせない。
    Compile,
}

/// 組版のエンジン。読み込んだフォントと、段落ごとの結果のキャッシュを持つ。
///
/// キャッシュは組版の結果を変えない（モジュールの説明）。持つのは直前の組版で使ったものだけで、組版のたびに、
/// その組版で使わなかったフォント・段落・行分割を捨てる。メモリの量は直前の文書の大きさで決まり、同じ
/// エンジンで別の文書を次々に組んでも増え続けない。すぐに捨てるには [`Engine::clear_caches`]。
///
/// `Send` と `Sync`（組版スレッドに移して使える）。
#[derive(Default)]
pub struct Engine {
    faces: HashMap<FontId, Face>,
    paras: HashMap<u128, Cached<Para>>,
    breaks: HashMap<u128, Cached<Vec<usize>>>,
    generation: u64,
    /// 文書全体最適化の罰（作るときに決める）。
    penalties: crate::CompilePenalties,
    relayout: crate::Relayout,
    /// 独自の色空間の言い換え（[`Engine::set_custom_colors`]）。
    custom_colors: Option<Box<crate::color::CustomColors>>,
}

/// 書き出したキャッシュのヘッダー（[`Engine::save_cache`]）。
#[cfg(feature = "cache")]
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct CacheHeader {
    magic: [u8; 8],
    format: u32,
    version: String,
}

#[cfg(feature = "cache")]
impl CacheHeader {
    fn current() -> CacheHeader {
        CacheHeader { magic: *b"waritsuk", format: 1, version: env!("CARGO_PKG_VERSION").to_owned() }
    }
}

/// 書き出す形：ヘッダーの後に、段落の中間表現と行分割の表。
#[cfg(feature = "cache")]
#[derive(serde::Serialize)]
struct CacheRef<'a> {
    header: CacheHeader,
    paras: Vec<(u128, &'a Para)>,
    breaks: Vec<(u128, &'a Vec<usize>)>,
}

/// 読む形（ヘッダーの後ろ）。
#[cfg(feature = "cache")]
type CacheBody = (Vec<(u128, Para)>, Vec<(u128, Vec<usize>)>);

struct Cached<T> {
    value: T,
    used: u64,
}

impl Engine {
    /// 文書全体最適化の罰を既定（[`crate::CompileStyle::Loose`]）にしたエンジン。文書全体最適化
    /// （[`Mode::Compile`]）は v0.12.0 から非推奨。
    pub fn new() -> Engine {
        Engine::default()
    }

    /// 文書全体最適化の罰を `penalties` にしたエンジン。罰は作った後には変えられない。
    pub fn with_penalties(penalties: crate::CompilePenalties) -> Engine {
        Engine { penalties, ..Engine::default() }
    }

    /// ページ参照・位置に依存する文言の組み直しの打ち切り方を `relayout` にする（[`Engine::layout_with`]）。
    pub fn set_relayout(&mut self, relayout: crate::Relayout) {
        self.relayout = relayout;
    }

    /// 独自の色空間の色（[`crate::Color::Custom`] の `space` と `components`）を、正典の色に言い換える関数を決める。
    /// 外典（[`crate::Apocrypha`]）は言い換えた色から作り、色の表の正典は指定のまま残す。`None` か `Custom` を
    /// 返したら、`Custom` の代わりの色から作る。関数を替えても段落は組み直さない（色は行の切れ目を変えない）。
    pub fn set_custom_colors(
        &mut self,
        f: impl Fn(&str, &[crate::Scaled]) -> Option<crate::Color> + Send + Sync + 'static,
    ) {
        self.custom_colors = Some(Box::new(f));
    }

    /// キャッシュ（読み込んだフォント、段落、行分割）を捨てる。次の組版はすべてを作り直すので遅くなるが、結果は
    /// 変わらない。
    pub fn clear_caches(&mut self) {
        self.faces.clear();
        self.paras.clear();
        self.breaks.clear();
    }

    /// キャッシュ（段落の中間表現と行分割）を `w` に書き出す（`cache` feature）。読み込んだフォントは書き出さない
    /// （フォントの中身から作り直す）。開き直した文書を [`Engine::load_cache`] で読んでから組めば、変わった段落だけを
    /// 組み直す。
    ///
    /// 形式は、ヘッダー（形式の番号とクレートの版）の後に表を続けた postcard。中の形はクレートの版ごとに変わりうる。
    #[cfg(feature = "cache")]
    pub fn save_cache(&self, w: impl std::io::Write) -> std::io::Result<()> {
        let snapshot = CacheRef {
            header: CacheHeader::current(),
            paras: self.paras.iter().map(|(k, c)| (*k, &c.value)).collect(),
            breaks: self.breaks.iter().map(|(k, c)| (*k, &c.value)).collect(),
        };
        postcard::to_io(&snapshot, w).map(|_| ()).map_err(std::io::Error::other)
    }

    /// [`Engine::save_cache`] で書き出したキャッシュを読み、今のキャッシュに足す（`cache` feature）。ヘッダーが
    /// 合わない（別の版のクレートが書いた）なら何も足さずに `Ok(false)` を返す。足した項目は、次の組版で使わなければ
    /// 捨てる（ほかのキャッシュと同じ）。
    ///
    /// 同じ版の番号のまま中のコードを変えたクレート（開発中のビルドなど）が書いたキャッシュは見分けられず、誤った
    /// 結果になりうる。そのときは読まないか、[`Engine::clear_caches`] で捨てる。
    #[cfg(feature = "cache")]
    pub fn load_cache(&mut self, mut r: impl std::io::Read) -> std::io::Result<bool> {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes)?;
        let Ok((header, rest)) = postcard::take_from_bytes::<CacheHeader>(&bytes) else { return Ok(false) };
        if header != CacheHeader::current() {
            return Ok(false);
        }
        let (paras, breaks): CacheBody = postcard::from_bytes(rest).map_err(std::io::Error::other)?;
        let used = self.generation;
        self.paras.extend(paras.into_iter().map(|(k, value)| (k, Cached { value, used })));
        self.breaks.extend(breaks.into_iter().map(|(k, value)| (k, Cached { value, used })));
        Ok(true)
    }

    /// 試験用：キャッシュの段落と行分割の鍵。
    #[cfg(all(test, feature = "cache"))]
    pub(crate) fn cache_keys(&self) -> (Vec<u128>, Vec<u128>) {
        let mut paras: Vec<u128> = self.paras.keys().copied().collect();
        let mut breaks: Vec<u128> = self.breaks.keys().copied().collect();
        paras.sort();
        breaks.sort();
        (paras, breaks)
    }

    /// 文書を組む。ページの飾りは組み込みのノンブル（[`crate::Pagination::folio_marks`]）だけ。
    pub fn layout(&mut self, doc: &Document, mode: Mode) -> Layout {
        self.layout_with(doc, mode, &|_: &PageInfo<'_>, _: &mut Canvas<'_>| {})
    }

    /// 文書を組み、ページありのモードでは、各ページに組み込みのノンブルと `decorate` の飾り（柱など）を描く。
    ///
    /// カウンタとその参照は原稿順で先に決め、ページ組版をやり直しても数え直さない。
    /// ページ参照（[`crate::PageRef`]）・位置に依存する文言（[`crate::PlaceRef`]）のある文書は、組んだ結果のアンカーの
    /// 位置から番号の字と文言を決めて組み直す。ページ参照の箱の幅は番号によらないので、組み方は変わらない。文言の
    /// 幅が変われば組み方も変わりうるので、決め直した文言が前と同じになるまで組み直す。回数の上限と、振動（前に
    /// 組んだ文言に戻る）したときに打ち切るかは [`crate::Relayout`]（既定は三度まで、打ち切らない）。最後の結果から
    /// 決めた文言が組んだ文言と違えば、診断を返す。
    pub fn layout_with(&mut self, doc: &Document, mode: Mode, decorate: &dyn Decorate) -> Layout {
        let mut diagnostics = Vec::new();
        let mut doc = std::borrow::Cow::Borrowed(doc);
        if crate::counters::has_counters(&doc) {
            crate::counters::resolve_counters(doc.to_mut(), &mut diagnostics);
        } else if !doc.counters.is_empty() {
            crate::counters::validate_declarations(&doc.counters, &mut diagnostics);
        }
        if !has_unresolved_refs(&doc) {
            let mut layout = self.layout_once(&doc, mode, decorate);
            layout.diagnostics.extend(diagnostics);
            return layout;
        }
        let mut current = doc.into_owned();
        let mut layout = self.layout_once(&current, mode, decorate);
        let mut missing = Vec::new();
        // 振動を見つけるための、組んだ組版と、それを組んだ文言。
        let mut history: Vec<(Vec<Option<String>>, Layout)> = Vec::new();
        let mut cycled = false;
        for _ in 0..self.relayout.passes {
            missing.clear();
            let used = ref_texts(&mut current);
            if !resolve_refs(&mut current, &layout, &mut missing) {
                break;
            }
            if self.relayout.stop_on_cycle {
                let chosen = ref_texts(&mut current);
                history.push((used, layout));
                if let Some(k) = history.iter().position(|(t, _)| *t == chosen) {
                    layout = history.swap_remove(k).1;
                    cycled = true;
                    break;
                }
            }
            layout = self.layout_once(&current, mode, decorate);
        }
        layout.diagnostics.extend(diagnostics);
        let unsettled = cycled || resolve_refs(&mut current.clone(), &layout, &mut Vec::new());
        missing.sort();
        missing.dedup();
        for (kind, name) in missing {
            layout.diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Input,
                source: SourceSpan::default(),
                message: crate::Message::ReferenceMissing { kind, name },
            });
        }
        if unsettled {
            layout.diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Input,
                source: SourceSpan::default(),
                message: crate::Message::PlaceTextUnsettled { stopped: cycled },
            });
        }
        layout
    }

    fn layout_once(&mut self, doc: &Document, mode: Mode, decorate: &dyn Decorate) -> Layout {
        self.generation += 1;
        let s = &doc.settings;
        let mut diagnostics = Vec::new();
        // 文書のフォント（重複を除く。上書き・代替のフォントも、使ったかによらず全部）。
        let mut fonts: Vec<crate::FontData> = Vec::new();
        let set = &s.fonts;
        let all = [&set.ja, &set.latin]
            .into_iter()
            .chain(set.overrides.iter().chain(&set.fallback).map(|r| &r.font))
            .chain(set.faces.iter().map(|f| &f.font));
        for f in all {
            if !fonts.contains(f) {
                fonts.push(f.clone());
            }
        }
        for f in &fonts {
            if let std::collections::hash_map::Entry::Vacant(e) = self.faces.entry(f.id()) {
                match Face::load(f) {
                    Some(face) => {
                        e.insert(face);
                    }
                    None => diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Settings,
                        source: SourceSpan::default(),
                        message: crate::Message::FontUnreadable,
                    }),
                }
            }
        }
        // この文書で使わないフォントを捨てる。
        self.faces.retain(|id, _| fonts.iter().any(|f| f.id() == *id));
        if !diagnostics.is_empty() {
            return Layout {
                pages: vec![],
                fonts,
                diagnostics,
                anchors: Vec::new(),
                colors: Vec::new(),
                specials: Vec::new(),
            };
        }
        let faces = Fonts::new(&s.fonts, &self.faces);
        let latin = faces.latin();
        // 並列注の領域は、ページありのモードで、文書にその種類の注があるときだけ取る（文書の全体で一つ）。
        let parallel_kinds = match s.page.mode {
            crate::PageMode::Paged { .. } => crate::notes::parallel_kinds(doc),
            crate::PageMode::Unpaged => Vec::new(),
        };
        let geometry = Geometry::new(s, latin.to_sp(latin.x_height(), s.font_size), &parallel_kinds);
        if let Some(msg) = geometry.check() {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Settings,
                source: SourceSpan::default(),
                message: msg,
            });
        }
        let ctx_key = context_key(s);
        let generation = self.generation;
        let latin_ex = latin.to_sp(latin.x_height(), s.font_size);
        let resolve = |l| crate::para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
        let object_cell = |lines| match lines {
            crate::BlockLines::Lines(n) => geometry.block_extent(n.max(1) as usize),
            crate::BlockLines::Length(l) => geometry.block_extent(geometry.lines_for(resolve(l))),
        };
        // 注の番号と後注のブロック。文書の段落は、下の並べ方と同じ順に数える。
        let mut notes = crate::notes::prepare(doc, geometry.measure(), s.ja_font_size(), resolve, &mut diagnostics);
        // 窓見出し（JLReq §4.1.10）の見出しの行と領域（ブロックの番号ごと）。
        let cut_ins: HashMap<usize, CutIn> = doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(bi, b)| match b {
                Block::Heading(h) if h.form == HeadingForm::CutIn => Some((bi, cut_in(h, s, &faces))),
                _ => None,
            })
            .collect();
        // 同行見出し（JLReq §4.1.9）と窓見出しは、すぐ後ろの段落と一つの段落にして組む（ブロックの番号ごと）。
        let run_ins = run_in_paragraphs(doc, &cut_ins);
        // 構造の節。組版のエンジンが作った段落（窓見出し・同行見出し）の節は、元の段落から作る。
        // コードブロックは、元の行ごとの段落の引用にして組む。
        let codes: HashMap<usize, Quote> = doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(bi, b)| match b {
                Block::Code(c) => Some((bi, crate::code::quote(c, &faces))),
                _ => None,
            })
            .collect();
        let code_of: HashMap<*const Quote, &crate::CodeBlock> = codes
            .iter()
            .filter_map(|(bi, q)| match &doc.blocks[*bi] {
                Block::Code(c) => Some((q as *const Quote, c)),
                _ => None,
            })
            .collect();
        let mut specials = crate::special::SpecialPlan::new(doc, &mut diagnostics);
        for (bi, q) in &codes {
            for p in &q.paragraphs {
                specials.adopt(p, *bi);
            }
        }
        for (bi, (p, with_next)) in &run_ins {
            let Block::Heading(h) = &doc.blocks[*bi] else { continue };
            let next = match (with_next, doc.blocks.get(bi + 1)) {
                (true, Some(Block::Paragraph(n))) => Some(Ok(n)),
                _ => None,
            };
            let from: Vec<Result<&Paragraph, usize>> = if cut_ins.contains_key(bi) {
                std::iter::once(Err(1)).chain(next).collect()
            } else {
                std::iter::once(Ok(&h.paragraph)).chain(next.map(|n| [Err(1), n]).into_iter().flatten()).collect()
            };
            specials.derive(p, origins(&from));
        }
        for (bi, c) in &cut_ins {
            if let Block::Heading(h) = &doc.blocks[*bi] {
                specials.derive(&c.paragraph, origins(&[Ok(&h.paragraph)]));
            }
        }
        for (made, body, map) in notes.origins() {
            specials.derive(made, map.iter().map(|m| m.map(|i| (body, i))));
        }
        let specials = specials;
        {
            // 一つにする段落の注を、後ろの段落にまとめる（文書の段落の番号は下の並べ方と同じに数える）。
            let mut k = 0;
            for (bi, b) in doc.blocks.iter().enumerate() {
                if let (Some((_, true)), Block::Heading(h)) = (run_ins.get(&bi), b) {
                    notes.join(k, k + h.paragraphs().count());
                }
                k += match b {
                    Block::Paragraph(_) => 1,
                    Block::Heading(h) => h.paragraphs().count(),
                    Block::Quote(q) => q.paragraphs.len(),
                    Block::TitlePage(t) => t.paragraphs().count(),
                    _ => 0,
                };
            }
        }

        // 段落（見出しの文字列も）ごとに、中間表現と行分割を（キャッシュから、なければ作って）得る。三つ目は文書の
        // 段落の番号（`Mode::Preview::focus` と注の番号の添え字。後注の本文の段落は `None`）。
        let mut paragraphs: Vec<(&Paragraph, Kind, Option<usize>)> = Vec::new();
        // 行の並びの元（段落の番号か、空き行の数）。
        let mut order = Vec::with_capacity(doc.blocks.len());
        let mut doc_para = 0;
        let mut caption_note = notes.caption_start;
        let mut endnotes = 0;
        // 同行見出しと一つにした段落のブロックの番号と、同行見出しの段落（`paragraphs` の番号）の見出し。
        let mut joined: Vec<usize> = Vec::new();
        let mut run_in_marks: HashMap<usize, &Heading> = HashMap::new();
        // 窓見出しと一つにした段落（`paragraphs` の番号）の窓見出し。
        let mut cut_in_of: HashMap<usize, &CutIn> = HashMap::new();
        // ページなしのモードでは、ブロックごとに区画を改める（[`crate::Page`]）。
        let unpaged = matches!(s.page.mode, crate::PageMode::Unpaged);
        let section = |order: &mut Vec<Slot<'_>>| {
            if unpaged {
                order.push(Slot::Break(PageBreak::Page));
            }
        };
        for (bi, b) in doc.blocks.iter().enumerate() {
            match b {
                Block::Paragraph(_) if joined.contains(&bi) => doc_para += 1,
                Block::Paragraph(p) => {
                    section(&mut order);
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push((p, Kind::Body, Some(doc_para)));
                    doc_para += 1;
                }
                Block::Heading(h) if matches!(h.form, HeadingForm::RunIn | HeadingForm::CutIn) => {
                    section(&mut order);
                    // 段落の番号は、見出しと後ろの段落の二つ分を数える（後ろの段落の番号で組む）。
                    let (p, with_next) = &run_ins[&bi];
                    // 副題は使わない（段落の番号だけ数える）。
                    doc_para += h.paragraphs().count();
                    let k = if *with_next {
                        joined.push(bi + 1);
                        doc_para
                    } else {
                        doc_para - h.paragraphs().count()
                    };
                    run_in_marks.insert(paragraphs.len(), h);
                    if let Some(c) = cut_ins.get(&bi) {
                        cut_in_of.insert(paragraphs.len(), c);
                    }
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push((p, Kind::Body, Some(k)));
                }
                Block::Heading(h) => {
                    section(&mut order);
                    order.push(Slot::Para(paragraphs.len()));
                    paragraphs.push((&h.paragraph, Kind::Heading(h), Some(doc_para)));
                    doc_para += 1;
                    // 副題は見出しのすぐ後ろの段落（行の並びには入れず、見出しの行取りの中に置く）。
                    if let Some(sub) = &h.subtitle {
                        paragraphs.push((&sub.paragraph, Kind::Subtitle(h), Some(doc_para)));
                        doc_para += 1;
                    }
                }
                Block::Quote(q) => {
                    section(&mut order);
                    for p in &q.paragraphs {
                        order.push(Slot::Para(paragraphs.len()));
                        paragraphs.push((p, Kind::Quote(q), Some(doc_para)));
                        doc_para += 1;
                    }
                }
                // コードブロックの行は文書の段落に数えない（注・焦点の番号を持たない）。
                Block::Code(c) => {
                    section(&mut order);
                    let q = &codes[&bi];
                    let keep = c.lines.len() > 1 && c.lines.len() <= c.style.keep_lines as usize;
                    if keep {
                        order.push(Slot::KeepStart(true));
                    }
                    for p in &q.paragraphs {
                        order.push(Slot::Para(paragraphs.len()));
                        paragraphs.push((p, Kind::Quote(q), None));
                    }
                    if keep {
                        order.push(Slot::KeepEnd);
                    }
                }
                Block::Endnotes => {
                    section(&mut order);
                    if let Some(q) = notes.endnotes(endnotes) {
                        for p in &q.paragraphs {
                            order.push(Slot::Para(paragraphs.len()));
                            paragraphs.push((p, Kind::Quote(q), None));
                        }
                    }
                    endnotes += 1;
                }
                Block::BlankLines(n) => {
                    section(&mut order);
                    order.push(Slot::Blank(*n))
                }
                Block::PageBreak(b) => order.push(Slot::Break(*b)),
                Block::NoFolio => order.push(Slot::NoFolio),
                Block::PageColor(c) => order.push(Slot::PageColor(c.as_ref())),
                Block::FloatBarrier => order.push(Slot::FloatBarrier),
                Block::KeepStart => order.push(Slot::KeepStart(false)),
                Block::KeepEnd => order.push(Slot::KeepEnd),
                Block::Overlay(o) => order.push(Slot::Overlay(o)),
                Block::OverlayEnd(name) => order.push(Slot::OverlayEnd(name)),
                Block::Object(o) => {
                    section(&mut order);
                    order.push(Slot::object(o, &mut paragraphs, &mut caption_note));
                }
                Block::TitlePage(t) => {
                    order.push(Slot::Break(PageBreak::Recto));
                    order.push(Slot::TitleStart);
                    for item in &t.content {
                        match item {
                            crate::TitleItem::Heading(h) => {
                                order.push(Slot::Para(paragraphs.len()));
                                paragraphs.push((&h.paragraph, Kind::Heading(h), Some(doc_para)));
                                doc_para += 1;
                                if let Some(sub) = &h.subtitle {
                                    paragraphs.push((&sub.paragraph, Kind::Subtitle(h), Some(doc_para)));
                                    doc_para += 1;
                                }
                            }
                            crate::TitleItem::Paragraph(p) => {
                                order.push(Slot::Para(paragraphs.len()));
                                paragraphs.push((p, Kind::Body, Some(doc_para)));
                                doc_para += 1;
                            }
                            crate::TitleItem::BlankLines(n) => order.push(Slot::Blank(*n)),
                            crate::TitleItem::Object(o) => {
                                order.push(Slot::object(o, &mut paragraphs, &mut caption_note))
                            }
                            crate::TitleItem::Overlay(o) => order.push(Slot::Overlay(o)),
                        }
                    }
                    order.push(Slot::TitleEnd(t));
                }
            }
        }
        // 文書の末尾の後注（ページなしのモードの脚注も）は、まとめて一つのブロックとして扱う。
        for q in notes.endnotes(endnotes).into_iter().chain(notes.trailing_footnotes()) {
            section(&mut order);
            for p in &q.paragraphs {
                order.push(Slot::Para(paragraphs.len()));
                paragraphs.push((p, Kind::Quote(q), None));
            }
        }
        // 脚注の領域に置く脚注の段落（行の並びには入れず、ページ組版が脚注の領域に置く）。脚注ごとの段落の範囲。
        let foot_paras: Vec<std::ops::Range<usize>> = notes
            .footnotes()
            .iter()
            .map(|(_, q)| {
                let from = paragraphs.len();
                paragraphs.extend(q.paragraphs.iter().map(|p| (p, Kind::Quote(q), None)));
                from..paragraphs.len()
            })
            .collect();
        let mut keys = Vec::with_capacity(paragraphs.len());
        // 段落ごとの行長と、行頭の字下げ（字下げ・字上げ、JLReq §3.5.2。見出し・引用も本文の字の大きさで
        // 解決する。引用の段落は引用の全体の字下げ・字上げを足す）。段抜きの見出しは、すべての段にわたる行長。
        let shapes: Vec<(Sp, Sp)> = paragraphs
            .iter()
            .map(|(p, kind, _)| {
                let (mut start, mut end) = (resolve(p.style.start_indent), resolve(p.style.end_indent));
                if let Some(l) = p.label() {
                    start += resolve(l.width) + resolve(l.gap);
                }
                if let Kind::Quote(q) = kind {
                    start += resolve(q.start_indent);
                    end += resolve(q.end_indent);
                }
                let measure = match kind {
                    Kind::Caption(o, _) => {
                        let wide = o
                            .float
                            .is_some_and(|f| matches!(f.area, crate::FloatArea::Page | crate::FloatArea::Spread));
                        let wrap = !wide && o.float.is_some_and(|f| f.wrap.is_some() || s.direction == Direction::Tate);
                        let measure = match (o.float.map(|f| f.area), geometry.spread_block()) {
                            (Some(crate::FloatArea::Spread), Some(rect)) => match s.direction {
                                Direction::Yoko => rect.width,
                                Direction::Tate => rect.height,
                            },
                            _ if wide => geometry.span_measure(),
                            _ => geometry.measure(),
                        };
                        o.length.map_or(if wrap { measure.half() } else { measure }, resolve).min(measure)
                    }
                    _ if kind.spans(&geometry) => geometry.span_measure(),
                    _ => geometry.measure(),
                };
                (measure - start - end, start)
            })
            .collect();
        for (i, (p, kind, doc_para)) in paragraphs.iter().enumerate() {
            let measure = shapes[i].0;
            let scale = kind.scale();
            let heading = match kind {
                Kind::Heading(h) | Kind::Subtitle(h) => Some(h.punctuation),
                _ => None,
            };
            let numbers = match kind {
                Kind::Caption(_, k) => notes.numbers(*k),
                _ => doc_para.map_or(&[][..], |k| notes.numbers(k)),
            };
            let key = paragraph_key(p, ctx_key, scale, heading, numbers);
            let entry = self.paras.entry(key).or_insert_with(|| {
                // 見出しは字の大きさを変え、本文の段落の字下げを使わない。
                let rules =
                    if heading.is_some() { Rules { indent: Length::Abs(Sp::ZERO), ..s.rules } } else { s.rules };
                let cx = Ctx {
                    fonts: faces.view(),
                    direction: s.direction,
                    ja_size: s.ja_font_size().scale(scale),
                    latin_size: s.font_size.scale(scale),
                    rules,
                    notes: &s.notes,
                    numbers,
                    heading_punctuation: heading.unwrap_or_default(),
                };
                Cached { value: para::build(p, &cx), used: generation }
            });
            entry.used = generation;
            let method = match mode {
                Mode::Preview { focus } if focus.is_some() && focus == *doc_para => match s.focus_breaking {
                    LineBreaking::Greedy => Method::Greedy,
                    LineBreaking::Optimal => Method::Optimal,
                },
                Mode::Preview { .. } | Mode::Compile => Method::Optimal,
            };
            let bkey = break_key(key, measure, method);
            if let std::collections::hash_map::Entry::Vacant(e) = self.breaks.entry(bkey) {
                let ends = line::break_lines(&entry.value, measure, method);
                e.insert(Cached { value: ends, used: generation });
            }
            self.breaks.get_mut(&bkey).expect("入れた").used = generation;
            keys.push((key, bkey));
        }
        // 使わなかったものを捨てる。
        self.paras.retain(|_, c| c.used == generation);
        self.breaks.retain(|_, c| c.used == generation);

        // 行を確定し、版面に積む要素（大きさと前の空き）を決める。
        let body = Piece {
            extent: geometry.block_extent(1),
            gap: geometry.leading(),
            on_grid: true,
            keep_with_body: false,
            break_before: None,
            column_breaks: 0,
            span: false,
            push: false,
            float: None,
            figure: false,
            flush_floats: false,
            keep: Sp::ZERO,
            adjustable: false,
            target: None,
        };
        // 文書全体最適化で決めた、段落（番号）の改行の位置。
        let overrides: std::cell::RefCell<HashMap<usize, Vec<crate::compile::LineEnd>>> = Default::default();
        // 段落 `i` の行を確定する（診断を足す）。
        let set_lines_of = |i: usize, diagnostics: &mut Vec<Diagnostic>| {
            let (key, bkey) = &keys[i];
            let para = &self.paras[key].value;
            let p = paragraphs[i].0;
            for (inline, msg) in &para.problems {
                let kind = match msg {
                    crate::Message::MissingGlyph { .. } => DiagnosticKind::MissingGlyph,
                    _ => DiagnosticKind::Input,
                };
                diagnostics.push(Diagnostic { kind, source: p.inlines[*inline as usize].source, message: msg.clone() });
            }
            // 大きさ・位置を変えた字が、隣の行の字の枠に掛かるか（行送りは変えない）。
            let reach = geometry.block_extent(2) - geometry.ja_size() - s.ja_font_size().half();
            for &(inline, before, after) in &para.extents {
                if before.max(after) > reach {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: p.inlines[inline as usize].source,
                        message: crate::Message::RaisedOverlapsLine,
                    });
                }
            }
            // 文書全体最適化で決めた行は、行ごとの行長と行頭の下げで組む（回り込む浮動体の横の行）。
            let set_lines = match overrides.borrow().get(&i) {
                Some(lines) => {
                    let mut start = 0;
                    lines
                        .iter()
                        .map(|l| {
                            let mut set = line::set_line(para, start, l.last, l.measure);
                            for x in &mut set.positions {
                                *x += l.indent;
                            }
                            start = l.last + 1;
                            set
                        })
                        .collect()
                }
                None => line::set_lines(para, &self.breaks[bkey].value, shapes[i].0),
            };
            for set in &set_lines {
                if set.overflow > Sp::ZERO {
                    let inline = para.units[set.start].inline as usize;
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Overfull,
                        source: p.inlines[inline].source,
                        message: crate::Message::Overfull { overflow: set.overflow },
                    });
                }
            }
            set_lines
        };
        let mut foot_diagnostics = Vec::new();
        // 脚注の行（脚注ごとに、段落の番号と行）と、脚注の領域の大きさ（JLReq §4.2.5）。
        let foot_sets: Vec<Vec<(usize, SetLine)>> = foot_paras
            .iter()
            .map(|r| {
                r.clone()
                    .flat_map(|i| set_lines_of(i, &mut foot_diagnostics).into_iter().map(move |l| (i, l)))
                    .collect()
            })
            .collect();
        // 注ごとの種類と、段の末尾の注の領域に置く注の行数（並列注は 0：ページ組版では置かない）。
        let foot_kinds: Vec<NoteKind> = notes.footnotes().iter().map(|(k, _)| *k).collect();
        let in_area = |k: NoteKind| crate::notes::placement(s.direction, k) == Some(crate::notes::Placement::Area);
        let foot_lines: Vec<usize> =
            foot_sets.iter().zip(&foot_kinds).map(|(l, &k)| if in_area(k) { l.len() } else { 0 }).collect();
        // 最後の段落を最も追い込んで組んだ（追い込み優先の改行で、行の数が最も少ない）脚注。行が減るときだけ。
        // （最後の段落、その前の段落の行の数、最後の段落の行）。
        let foot_tight: Vec<Option<(usize, usize, Vec<SetLine>)>> = foot_paras
            .iter()
            .zip(&foot_sets)
            .zip(&foot_kinds)
            .map(|((r, sets), &k)| {
                if !in_area(k) {
                    return None;
                }
                let i = r.end.checked_sub(1).filter(|&i| i >= r.start)?;
                let para = &self.paras[&keys[i].0].value;
                let ends = line::break_lines(para, shapes[i].0, Method::Greedy);
                let kept = sets.iter().filter(|(p, _)| *p != i).count();
                if kept + ends.len() >= sets.len() {
                    return None;
                }
                Some((i, kept, line::set_lines(para, &ends, shapes[i].0)))
            })
            .collect();
        let tight_lines: Vec<Option<usize>> =
            foot_tight.iter().map(|t| t.as_ref().map(|(_, kept, l)| kept + l.len())).collect();
        // 種類 `k` の注の字の大きさと行間。
        let note_metrics = |k: NoteKind| {
            let style = s.notes.style(k);
            let scale = if style.size.0 > 0 { style.size } else { Scaled::ONE };
            let size = s.ja_font_size().scale(scale);
            let leading = match style.leading {
                Some(l) => para::resolve_length(l, size, s.font_size.scale(scale), latin_ex.scale(scale)),
                None => geometry.leading().scale(scale),
            };
            (size, leading)
        };
        let area_kind = match s.direction {
            Direction::Yoko => NoteKind::Footnote,
            Direction::Tate => NoteKind::Sidenote,
        };
        let (foot_size, foot_leading) = note_metrics(area_kind);
        // 文書全体最適化（コンパイルの方式）：一度組んだ要素の並びから、本文の段落の行分割と段への送りを決め、
        // それで組み直す（二度目の組み方は、決めた行分割と送りを使う）。
        let paged = matches!(s.page.mode, crate::PageMode::Paged { .. });
        let compile = matches!(mode, Mode::Compile) && paged;
        let keep_at_verso = s.direction == Direction::Tate && s.rules.heading.keep_at_even_page_end;
        let mut pushes: Option<Vec<bool>> = None;
        let diagnostics_mark = diagnostics.len();
        let (rows, pieces, piece_notes, no_folio, overlays, page_colors) = loop {
            let mut rows: Vec<Row> = Vec::new();
            let mut pieces: Vec<Piece> = Vec::new();
            // 本文の段落の行の要素の範囲（段落の番号、最初の要素の番号）と、中扉の中の段落。
            let mut fixed_paras: Vec<usize> = Vec::new();
            let mut in_title = false;
            // 分割禁止のまとまり：開いているものの最初の要素の番号と、閉じたものの範囲（最初の要素、終わりの次）。
            let mut keep_open: Option<usize> = None;
            let mut keep_depth = 0u32;
            let mut keeps: Vec<(usize, usize)> = Vec::new();
            // 要素ごとの、合印のある脚注（脚注の領域に置くもの）。
            let mut piece_notes: Vec<Vec<usize>> = Vec::new();
            // 改ページ：その後ろの最初の要素の番号と始め方。
            let mut breaks: Vec<(usize, PageBreak)> = Vec::new();
            // 中扉の中身の最初の要素の番号と、ノンブルを置かないページの最初の要素の番号。
            let mut title_start = 0;
            let mut no_folio: Vec<usize> = Vec::new();
            // ページの地の色の変更と、その後ろの最初の要素の番号（文書の順）。
            let mut page_colors: Vec<(usize, Option<&crate::Fill>)> = Vec::new();
            // 浮動体の強制排出：その後ろの最初の要素の番号。
            let mut barriers: Vec<usize> = Vec::new();
            // 重ねて描くものと、その後ろの最初の要素の番号（文書の順）。
            // 重ねて描くものと、その終わり（`Err` は名前）。次の要素の番号と。
            let mut overlays: Vec<(usize, Result<&crate::Overlay, &str>)> = Vec::new();
            for slot in &order {
                let i = match *slot {
                    Slot::Para(i) => {
                        if in_title || keep_open.is_some() {
                            fixed_paras.push(i);
                        }
                        i
                    }
                    Slot::TitleStart => {
                        in_title = true;
                        title_start = pieces.len();
                        continue;
                    }
                    Slot::TitleEnd(t) => {
                        in_title = false;
                        // 中身の全体を版面の中央に置く：前に空き行を入れる。
                        let content = pieces[title_start..]
                            .iter()
                            .enumerate()
                            .fold(Sp::ZERO, |end, (k, p)| end + if k == 0 { Sp::ZERO } else { p.gap } + p.extent);
                        let mut slots = 1;
                        while geometry.block_extent(slots) < content {
                            slots += 1;
                        }
                        let k = match s.page.mode {
                            crate::PageMode::Paged { .. } => geometry.lines_per_page().saturating_sub(slots) / 2,
                            crate::PageMode::Unpaged => 0,
                        };
                        for _ in 0..k {
                            rows.insert(title_start, Row::Blank);
                            pieces.insert(title_start, body);
                        }
                        for (n, _) in overlays.iter_mut().filter(|(n, _)| *n >= title_start) {
                            *n += k;
                        }
                        piece_notes.resize(pieces.len() - k, Vec::new());
                        piece_notes.splice(title_start..title_start, std::iter::repeat_n(Vec::new(), k));
                        if !t.folio {
                            no_folio.push(title_start);
                        }
                        let after = match t.kind {
                            crate::TitlePageKind::Full => PageBreak::Recto,
                            crate::TitlePageKind::Half => PageBreak::Page,
                        };
                        breaks.push((pieces.len(), after));
                        continue;
                    }
                    Slot::NoFolio => {
                        no_folio.push(pieces.len());
                        continue;
                    }
                    Slot::PageColor(c) => {
                        page_colors.push((pieces.len(), c));
                        continue;
                    }
                    Slot::FloatBarrier => {
                        barriers.push(pieces.len());
                        continue;
                    }
                    Slot::KeepStart(implicit) => {
                        keep_depth += 1;
                        if keep_depth == 1 {
                            keep_open = Some(pieces.len());
                        } else if !implicit {
                            diagnostics.push(Diagnostic {
                                kind: DiagnosticKind::Input,
                                source: SourceSpan::default(),
                                message: crate::Message::NestedKeep,
                            });
                        }
                        continue;
                    }
                    Slot::KeepEnd => {
                        if keep_depth == 0 {
                            diagnostics.push(Diagnostic {
                                kind: DiagnosticKind::Input,
                                source: SourceSpan::default(),
                                message: crate::Message::KeepEndWithoutStart,
                            });
                            continue;
                        }
                        keep_depth -= 1;
                        if keep_depth == 0
                            && let Some(from) = keep_open.take()
                        {
                            keeps.push((from, pieces.len()));
                        }
                        continue;
                    }
                    Slot::Overlay(o) => {
                        overlays.push((pieces.len(), Ok(o)));
                        continue;
                    }
                    Slot::OverlayEnd(name) => {
                        overlays.push((pieces.len(), Err(name)));
                        continue;
                    }
                    Slot::Object(o, caption) => {
                        let cell = object_cell(o.lines);
                        let mut extent = cell;
                        let caption = caption.zip(o.caption.as_ref()).map(|(para, c)| {
                            let lines = set_lines_of(para, &mut diagnostics);
                            if let Kind::Caption(_, k) = paragraphs[para].1 {
                                piece_notes.resize(pieces.len(), Vec::new());
                                piece_notes.push(notes.footnote_ids(k).iter().flatten().copied().collect());
                            }
                            let gap = resolve(c.gap);
                            let height = geometry.block_extent(lines.len());
                            let pitch = geometry.ja_size() + geometry.leading();
                            extent = geometry
                                .block_extent(geometry.lines_for(cell + gap + Sp(pitch.0 * lines.len() as i64)));
                            let (object_start, caption_start) = match c.side {
                                crate::CaptionSide::Before => (height + gap, Sp::ZERO),
                                crate::CaptionSide::After => (Sp::ZERO, cell + gap),
                            };
                            CaptionLines { para, lines, caption_start, object_start }
                        });
                        rows.push(Row::Object(o, caption));
                        let (head_off, side_off) = float_offset(o, s, latin_ex);
                        pieces.push(Piece {
                            extent: (extent + head_off).max(Sp::ZERO),
                            figure: o.float.is_none(),
                            float: o.float.map(|f| crate::page::FloatSpec {
                                area: match (f.area, mode) {
                                    (crate::FloatArea::Here, Mode::Compile) => {
                                        diagnostics.push(Diagnostic {
                                            kind: DiagnosticKind::Input,
                                            source: o.object.source,
                                            message: crate::Message::HereFloatInCompile,
                                        });
                                        crate::FloatArea::TopOrBottom
                                    }
                                    (a, _) => a,
                                },
                                wrap: f.wrap,
                                window: f.window,
                                // 回り込むとき行から削る長さ：浮動体の長さ（既定は行長の半分）と全角の空き。
                                cut: o.length.map_or(geometry.measure().half(), |l| {
                                    para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex)
                                }) + s.ja_font_size()
                                    + side_off,
                            }),
                            ..body
                        });
                        continue;
                    }
                    Slot::Break(b) => {
                        breaks.push((pieces.len(), b));
                        continue;
                    }
                    Slot::Blank(n) => {
                        rows.extend((0..n).map(|_| Row::Blank));
                        pieces.extend((0..n).map(|_| body));
                        continue;
                    }
                };
                let (_, kind, doc_para) = paragraphs[i];
                let set_lines = set_lines_of(i, &mut diagnostics);
                // 行ごとの、合印のある脚注。
                let para = &self.paras[&keys[i].0].value;
                let ids = doc_para.map_or(&[][..], |k| notes.footnote_ids(k));
                let notes_of = |set: &SetLine| -> Vec<usize> {
                    ids.iter()
                        .zip(&para.note_units)
                        .filter_map(|(id, &u)| id.filter(|_| (set.start..=set.last).contains(&(u as usize))))
                        .collect()
                };
                piece_notes.resize(pieces.len(), Vec::new());
                match kind {
                    Kind::Body => {
                        let p = paragraphs[i].0;
                        // 回り込ませる外部オブジェクトの行（最初の `k` 行）は、ページで分けない一つの要素にする。
                        let k = para.run_around.map_or(0, |(k, _)| k).min(set_lines.len());
                        let mut set_lines = set_lines.into_iter();
                        if k > 0 {
                            let group: Vec<SetLine> = set_lines.by_ref().take(k).collect();
                            let n = para.run_around.map_or(k, |(n, _)| n);
                            piece_notes.push(group.iter().flat_map(notes_of).collect());
                            pieces.push(Piece { extent: geometry.block_extent(n), ..body });
                            rows.push(Row::Lines(i, group));
                        }
                        let adjustable = adjustable(para, in_title || keep_open.is_some());
                        for set in set_lines {
                            piece_notes.push(notes_of(&set));
                            pieces.push(Piece {
                                extent: geometry.block_extent(line_lines(para, p, &set, &geometry).0 as usize),
                                adjustable,
                                ..body
                            });
                            rows.push(Row::Line(i, set));
                        }
                    }
                    Kind::Quote(q) => {
                        // 引用の最初の行の前は基本版面の行間、引用の中（段落の間も）は引用の行間。
                        let size = s.ja_font_size().scale(kind.scale());
                        let leading = quote_leading(q, s, &geometry, latin_ex);
                        let first =
                            !(i > 0 && matches!(paragraphs[i - 1].1, Kind::Quote(prev) if std::ptr::eq(prev, q)));
                        for (j, set) in set_lines.into_iter().enumerate() {
                            piece_notes.push(notes_of(&set));
                            let gap = if first && j == 0 { geometry.leading() } else { leading };
                            let extra = geometry
                                .block_extent(line_lines(para, paragraphs[i].0, &set, &geometry).0 as usize)
                                - geometry.ja_size();
                            pieces.push(Piece { extent: size + extra, gap, on_grid: false, ..body });
                            rows.push(Row::Line(i, set));
                        }
                    }
                    Kind::Caption(..) => unreachable!("キャプションは図版と一緒に置く"),
                    Kind::Subtitle(_) => unreachable!("副題は見出しと一緒に置く"),
                    Kind::Heading(h) => {
                        let sub = h.subtitle.is_some().then(|| (i + 1, set_lines_of(i + 1, &mut diagnostics)));
                        let after_heading = matches!(rows.last(), Some(Row::Heading { .. }));
                        let lines = if after_heading { h.lines_after_heading.unwrap_or(h.lines) } else { h.lines };
                        let slots = lines.max(1) as usize;
                        rows.push(Row::Heading { para: i, lines: set_lines, sub });
                        pieces.push(Piece {
                            extent: geometry.block_extent(slots),
                            keep_with_body: true,
                            span: kind.spans(&geometry),
                            ..body
                        });
                    }
                }
            }

            // 続けて書いた改ページは後のものを使う。改段だけは続けた数を数える。
            for (n, b) in breaks {
                if let Some(piece) = pieces.get_mut(n) {
                    piece.column_breaks = match (piece.break_before, b) {
                        (Some(PageBreak::Column), PageBreak::Column) => piece.column_breaks + 1,
                        (_, PageBreak::Column) => 1,
                        _ => 0,
                    };
                    piece.break_before = Some(b);
                }
            }
            if keep_open.is_some() {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::Input,
                    source: SourceSpan::default(),
                    message: crate::Message::KeepWithoutEnd,
                });
            }
            for &(from, to) in &keeps {
                let extent = geometry.run_extent(&pieces[from..to]);
                if extent > geometry.capacity() {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::Input,
                        source: SourceSpan::default(),
                        message: crate::Message::KeepTooLong,
                    });
                }
                if let Some(first) = pieces.get_mut(from) {
                    first.keep = extent.max(Sp(1));
                }
            }
            for &n in &barriers {
                if let Some(piece) = pieces.get_mut(n) {
                    piece.flush_floats = true;
                }
            }
            piece_notes.resize(pieces.len(), Vec::new());
            if let Some(push) = pushes.take() {
                for (piece, push) in pieces.iter_mut().zip(push) {
                    piece.push = push;
                }
                break (rows, pieces, piece_notes, no_folio, overlays, page_colors);
            }
            // 行長を変える浮動体（回り込み）のある文書は、プレビューも行と割り付けを一緒に決める（選択肢は一通り）。
            let wraps = paged && pieces.iter().any(|p| p.float.is_some_and(|f| f.wraps(s.direction)));
            let choices = match (compile, wraps) {
                (true, _) => crate::compile::Choices::All,
                (false, true) => crate::compile::Choices::Preview,
                (false, false) => break (rows, pieces, piece_notes, no_folio, overlays, page_colors),
            };
            let (ends, push) = self.compile_plan(&CompileInput {
                geometry: &geometry,
                keep_at_verso,
                foot_lines: &foot_lines,
                tight_lines: &tight_lines,
                foot_size,
                foot_leading,
                direction: s.direction,
                rows: &rows,
                pieces: &pieces,
                piece_notes: &piece_notes,
                paragraphs: &paragraphs,
                keys: &keys,
                shapes: &shapes,
                fixed_paras: &fixed_paras,
                notes: &notes,
                body,
                choices,
                figure_lines: s.rules.figure_lines,
            });
            *overrides.borrow_mut() = ends;
            pushes = Some(push);
            diagnostics.truncate(diagnostics_mark);
        };
        diagnostics.append(&mut foot_diagnostics);

        // ページ（区画）に分ける：行の並びごとに、ページと版面の中の位置を決める。
        let foot = footnotes(&piece_notes, &foot_lines, &tight_lines, (foot_size, foot_leading), s.direction);
        let paginated = geometry.paginate(&pieces, keep_at_verso, &foot);
        let placed = &paginated.placed;
        // アンカーと名前の付いたブロックの外部オブジェクトの置かれたページ（同じ名前は最初のもの）。
        let mut anchors: Vec<crate::AnchorPlace> = Vec::new();
        {
            let mut add = |name: &str, at: &Placed| {
                if !anchors.iter().any(|a| a.name == name) {
                    anchors.push(crate::AnchorPlace {
                        name: name.into(),
                        page: at.page,
                        folio: geometry.folio(at.page),
                        column: at.column,
                        offset: at.start,
                    });
                }
            };
            let in_lines = |i: usize, sets: &[&SetLine], at: &Placed, add: &mut dyn FnMut(&str, &Placed)| {
                let para = &self.paras[&keys[i].0].value;
                for &(idx, u) in &para.anchors {
                    if sets.iter().any(|set| (set.start..=set.last).contains(&u)) {
                        match &paragraphs[i].0.inlines[idx as usize].kind {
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
                                let line_at =
                                    Placed { start: at.start + c.caption_start + Sp(j as i64 * pitch.0), ..*at };
                                in_lines(c.para, &[line], &line_at, &mut add);
                            }
                        }
                    }
                    Row::Blank => {}
                }
            }
        }
        // 並列注（§4.2.7）：種類ごとに、ページごとの合印の行の位置に揃えて置く。
        let parallel_lines: Vec<(NoteKind, crate::parallel::Line, Sp)> = parallel_kinds
            .iter()
            .flat_map(|&kind| {
                let (size, leading) = note_metrics(kind);
                let mut marks: Vec<Vec<(usize, Sp)>> = Vec::new();
                for (ids, p) in piece_notes.iter().zip(placed) {
                    for &id in ids.iter().filter(|&&id| foot_kinds[id] == kind) {
                        marks.resize(marks.len().max(p.page + 1), Vec::new());
                        marks[p.page].push((id, p.start));
                    }
                }
                let lines: Vec<usize> = foot_sets.iter().map(Vec::len).collect();
                let area = crate::parallel::Area { capacity: geometry.capacity(), extent: size, leading };
                crate::parallel::place(&area, &marks, &lines).into_iter().map(move |l| (kind, l, size))
            })
            .collect();
        // 見開きの浮動体は、置いたページの次のページも使う。
        let spread_end = placed.iter().zip(&pieces).filter_map(|(p, piece)| {
            piece.float.filter(|f| f.area == crate::FloatArea::Spread && paged).map(|_| p.page + 2)
        });
        let page_count = placed
            .iter()
            .chain(paginated.foot_lines.iter().map(|l| &l.at))
            .map(|p| p.page + 1)
            .chain(spread_end)
            .chain(parallel_lines.iter().map(|(_, l, _)| l.page + 1))
            .max()
            .unwrap_or(0);
        let mut used = vec![Sp::ZERO; page_count];
        // 要素のないページ（改丁などで入れた白ページ）。
        let mut blank = vec![true; page_count];
        // ノンブルを置かないページ（中扉と `Block::NoFolio`）：その要素の置かれたページ。
        let mut folio_hidden = vec![false; page_count];
        // ページの地の色：変更の置かれたページから後ろ（同じページなら後の変更）。
        let mut page_fill: Vec<Option<&crate::Fill>> = vec![s.page.color.as_ref(); page_count];
        for &(n, c) in &page_colors {
            if let Some(p) = placed.get(n).map(|p| p.page).or(page_count.checked_sub(1)) {
                page_fill[p..].fill(c);
            }
        }
        for &n in &no_folio {
            if let Some(p) = placed.get(n).map(|p| p.page).or(page_count.checked_sub(1)) {
                folio_hidden[p] = true;
            }
        }
        for (piece, p) in pieces.iter().zip(placed) {
            used[p.page] = used[p.page].max(p.start + piece.extent);
            blank[p.page] = false;
            if paged && piece.float.is_some_and(|f| f.area == crate::FloatArea::Spread) {
                blank[p.page + 1] = false;
            }
        }
        for l in &paginated.foot_lines {
            used[l.at.page] = used[l.at.page].max(l.at.start + foot_size);
            blank[l.at.page] = false;
        }
        for (_, l, _) in &parallel_lines {
            blank[l.page] = false;
        }

        geometry.set_sections(used.clone());
        // 表示リストを作る。
        let pitch = geometry.block_extent(2) - geometry.ja_size();
        let palette = std::cell::RefCell::new(crate::color::Palette::default());
        let resolve_width = |l| para::resolve_length(l, geometry.ja_size(), s.font_size, latin_ex);
        let emit = Emit {
            direction: s.direction,
            connect_dashes: s.rules.connect_dashes,
            fonts: &faces,
            pitch,
            colors: Some(crate::engine::EmitColors {
                palette: &palette,
                custom: self.custom_colors.as_deref(),
                resolve: &resolve_width,
            }),
            specials: Some(&specials),
        };
        // 名前の付いたインライン・ブロックの外部オブジェクトの、ページと箱（重ねて描くものの置き場所）。
        let mut named: HashMap<&str, (usize, Rect)> = HashMap::new();
        let mut items_of: Vec<Vec<DisplayItem>> = (0..page_count).map(|_| Vec::new()).collect();
        let emit_caption = |c: &CaptionLines, origin: Sp, first: Sp, (page, items): (usize, &mut Vec<DisplayItem>)| {
            let i = c.para;
            let advance = if s.direction == Direction::Yoko { pitch } else { -pitch };
            for (j, line) in c.lines.iter().enumerate() {
                emit.line(
                    &self.paras[&keys[i].0].value,
                    paragraphs[i].0,
                    line,
                    (origin + shapes[i].1, first + Sp(advance.0 * j as i64)),
                    s.ja_font_size(),
                    (page, &mut *items),
                );
            }
        };
        let mut headings = Vec::new();
        for ((row, piece), &Placed { page: page_no, column, start }) in rows.iter().zip(&pieces).zip(placed) {
            let items = &mut items_of[page_no];
            match row {
                Row::Blank => {}
                Row::Object(o, cap)
                    if piece.float.is_some_and(|f| f.area == crate::FloatArea::Spread)
                        && geometry.paper().is_some() =>
                {
                    let (paper_w, paper_h, _) = geometry.paper().expect("ページあり");
                    // 見開きの左右のページと、左のページの座標での二ページの版面にわたる矩形。
                    let pair = [page_no, page_no + 1];
                    let left_of = |p: usize| geometry.place(p).is_some_and(|pl| pl.side == crate::PageSide::Left);
                    let (left, right) = if left_of(pair[0]) { (pair[0], pair[1]) } else { (pair[1], pair[0]) };
                    let area = geometry.spread_block().expect("ページあり");
                    let block = match o.lines {
                        crate::BlockLines::Length(l) => resolve(l),
                        crate::BlockLines::Lines(n) => geometry.block_extent(n.max(1) as usize),
                    };
                    let (w, h) = match s.direction {
                        Direction::Yoko => (o.length.map_or(area.width, resolve), block),
                        Direction::Tate => (block, o.length.map_or(area.height, resolve)),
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
                        let offset = c.object_start + (object_cell(o.lines) - block).half();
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
                        named.entry(name.as_str()).or_insert((left.min(right), rect));
                    }
                    let paper = Rect { x: Sp::ZERO, y: Sp::ZERO, width: paper_w, height: paper_h };
                    for (p, shift) in [(left, Sp::ZERO), (right, paper_w)] {
                        if let Some(items) = items_of.get_mut(p) {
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
                                emit_caption(c, origin, center, (page_no, items));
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
                    let wrap = piece.float.filter(|f| f.wraps(s.direction));
                    let default_length = if wrap.is_some() { measure.half() } else { measure };
                    let mut length = o
                        .length
                        .map_or(default_length, |l| para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex));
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
                    let (head_off, side_off) = float_offset(o, s, latin_ex);
                    let cell = object_cell(o.lines);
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
                    };
                    if let Some(c) = cap {
                        let (origin, center) =
                            geometry.line_origin(page_no, column, start + c.caption_start + s.ja_font_size().half());
                        emit_caption(c, origin + inline, center, (page_no, items));
                    }
                    let start = start + cap.as_ref().map_or(Sp::ZERO, |c| c.object_start);
                    // 長さで指定した行取りは、オブジェクトを行取りの中央に置く。
                    let (start, extent) = match o.lines {
                        crate::BlockLines::Length(l) => {
                            let h = para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
                            (start + (cell - h).half(), h)
                        }
                        crate::BlockLines::Lines(_) => (start, cell),
                    };
                    let rect = geometry.area(page_no, column, start, extent, inline, length);
                    if let Some(name) = &o.object.name {
                        named.entry(name.as_str()).or_insert((page_no, rect));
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
                    // 字の行の中心の、要素の先頭からの位置。一行の要素は最後の行（前は、何行かを取る外部
                    // オブジェクトの分）、回り込ませる行は先頭から順に。
                    let size = s.ja_font_size().scale(paragraphs[*pi].1.scale());
                    let lines: Vec<(&SetLine, Sp)> = match row {
                        Row::Lines(_, sets) => sets
                            .iter()
                            .enumerate()
                            .map(|(j, set)| (set, geometry.block_extent(j + 1) - size.half()))
                            .collect(),
                        Row::Line(_, set) => {
                            let para = &self.paras[&keys[*pi].0].value;
                            let centered = line_lines(para, paragraphs[*pi].0, set, &geometry).1;
                            vec![(set, if centered { piece.extent.half() } else { piece.extent - size.half() })]
                        }
                        _ => unreachable!("段落の行"),
                    };
                    let para = &self.paras[&keys[*pi].0].value;
                    let p = paragraphs[*pi].0;
                    // コードブロックの背景：行送りの全体（行と行間）を、行長いっぱいに塗る。
                    let code_fill = match paragraphs[*pi].1 {
                        Kind::Quote(q) => code_of
                            .get(&(q as *const Quote))
                            .and_then(|c| c.style.background.as_ref())
                            .map(|f| (f, size + quote_leading(q, s, &geometry, latin_ex))),
                        _ => None,
                    };
                    for &(_, at) in lines.iter().filter(|_| code_fill.is_some()) {
                        let (fill, pitch) = code_fill.expect("塗る");
                        let (origin, center) = geometry.line_origin(page_no, column, start + at);
                        let measure = geometry.measure();
                        let rect = match s.direction {
                            Direction::Yoko => {
                                Rect { x: origin, y: center - pitch.half(), width: measure, height: pitch }
                            }
                            Direction::Tate => {
                                Rect { x: center - pitch.half(), y: origin, width: pitch, height: measure }
                            }
                        };
                        emit.block_fill(fill, rect, emit.specials.and_then(|sp| sp.of(p, 0)), &mut *items);
                    }
                    for (set, at) in lines {
                        if set.start == 0
                            && let Some(h) = run_in_marks.get(pi)
                        {
                            headings.push(HeadingMark {
                                page: page_no,
                                level: h.level,
                                text: HeadingMark::text_of(&h.paragraph),
                            });
                        }
                        let (origin, center) = geometry.line_origin(page_no, column, start + at);
                        for (inline, rect) in
                            emit.line(para, p, set, (origin + shapes[*pi].1, center), size, (page_no, &mut *items))
                        {
                            if let Some(c) = cut_in_of.get(pi).filter(|_| inline == 0) {
                                // 窓見出しの領域：外部オブジェクトの代わりに、見出しの行を置く。
                                items.retain(
                                    |i| !matches!(i, DisplayItem::Object(o) if o.rect == rect && o.key.is_empty()),
                                );
                                let em = s.ja_font_size();
                                let n = c.sets.len() as i64;
                                let gap = Sp(c.size.0 / 4);
                                let total = Sp(c.size.0 * n) + Sp(gap.0 * (n - 1));
                                for (k, hs) in c.sets.iter().enumerate() {
                                    let off = (geometry.block_extent(c.take) - total).max(Sp::ZERO).half()
                                        + c.size.half()
                                        + Sp((c.size.0 + gap.0) * k as i64);
                                    let (o, ctr) = geometry.line_origin(page_no, column, start + off);
                                    let at = (o + shapes[*pi].1 + em.half(), ctr);
                                    emit.line(&c.para, &c.paragraph, hs, at, c.size, (page_no, &mut *items));
                                }
                                continue;
                            }
                            if let InlineKind::Object(o) = &p.inlines[inline as usize].kind
                                && let Some(name) = &o.object.name
                            {
                                named.entry(name.as_str()).or_insert((page_no, rect));
                            }
                        }
                    }
                }
                Row::Heading { para: pi, lines, sub } => {
                    let Kind::Heading(h) = paragraphs[*pi].1 else { unreachable!("見出しの行の並び") };
                    headings.push(HeadingMark {
                        page: page_no,
                        level: h.level,
                        text: HeadingMark::text_of(&h.paragraph),
                    });
                    // 行取りの領域の中央に、見出しの行（と副題の行）の全体の中央を合わせる。収まらなければ、行取りの
                    // 始めにそろえ、後ろに重ねる（行取りは指定どおり）。
                    let sub_gap = h.subtitle.as_ref().and_then(|t| t.gap).map(resolve);
                    let (centers, extent) =
                        heading_stack(s, h, lines.len(), sub.as_ref().map(|(_, l)| (l.len(), sub_gap)));
                    // 指定があれば行取りの始めからその距離に、なければ中央に置く。
                    let at = match h.offset.filter(|_| h.form == crate::HeadingForm::Block) {
                        Some(o) => start + resolve(o) + extent.half(),
                        None => start + piece.extent.max(extent).half(),
                    };
                    let (origin, mid) = geometry.line_origin(page_no, column, at);
                    let sign = if s.direction == Direction::Tate { -1 } else { 1 };
                    let all =
                        lines.iter().map(|l| (*pi, l)).chain(sub.iter().flat_map(|(si, l)| l.iter().map(|l| (*si, l))));
                    for ((p, set), (c, size)) in all.zip(centers) {
                        let center = Sp(mid.0 + sign * (c - extent.half()).0);
                        let para = &self.paras[&keys[p].0].value;
                        emit.line(
                            para,
                            paragraphs[p].0,
                            set,
                            (origin + shapes[p].1, center),
                            size,
                            (page_no, &mut *items),
                        );
                    }
                }
            }
        }
        // 脚注の区切りの罫（行長の 1/3、段の行頭に揃える）と、脚注の行（本文の後ろ。文字の選択は表示リストの順）。
        // 罫から段の末尾までを、段の末尾の注の領域（`Region::Notes`）として公開する。
        let mut note_regions: Vec<Vec<(Region, Rect)>> = vec![Vec::new(); items_of.len()];
        for &Placed { page, column, start } in &paginated.foot_rules {
            let area =
                geometry.area(page, column, start, geometry.extent_of(page) - start, Sp::ZERO, geometry.measure());
            note_regions[page].push((Region::Notes(column as u32), area));
            let (x, y) = geometry.line_origin(page, column, start);
            let (len, thick) = (Sp(geometry.measure().0 / 3), foot.rule);
            let rect = match s.direction {
                Direction::Yoko => Rect { x, y, width: len, height: thick },
                Direction::Tate => Rect { x: y - thick, y: x, width: thick, height: len },
            };
            items_of[page].push(DisplayItem::Rule(crate::RuleItem::new(rect, None, None)));
        }
        for l in &paginated.foot_lines {
            let (pi, set) = match &foot_tight[l.note] {
                Some((i, kept, lines)) if paginated.tightened[l.note] && l.line >= *kept => (i, &lines[l.line - kept]),
                _ => {
                    let (i, set) = &foot_sets[l.note][l.line];
                    (i, set)
                }
            };
            let (origin, center) = geometry.line_origin(l.at.page, l.at.column, l.at.start + foot_size.half());
            let para = &self.paras[&keys[*pi].0].value;
            emit.line(
                para,
                paragraphs[*pi].0,
                set,
                (origin + shapes[*pi].1, center),
                foot_size,
                (l.at.page, &mut items_of[l.at.page]),
            );
        }
        for &(kind, l, size) in &parallel_lines {
            let (pi, set) = &foot_sets[l.note][l.line];
            let (origin, center) = geometry.parallel_origin(kind, l.page, l.start + size.half());
            let para = &self.paras[&keys[*pi].0].value;
            emit.line(
                para,
                paragraphs[*pi].0,
                set,
                (origin + shapes[*pi].1, center),
                size,
                (l.page, &mut items_of[l.page]),
            );
        }
        // 本文の層の名前（インライン・ブロックの外部オブジェクトの名前。重なりの順で本文の層を指す）。
        let text_names: std::collections::HashSet<&str> = named.keys().copied().collect();
        // 重ねて描くものの、描くページ（文書の順）。
        let page_of = |n: usize| placed.get(n).map(|p| p.page).or(page_count.checked_sub(1));
        let mut overlays_of: Vec<Vec<&crate::Overlay>> = vec![Vec::new(); page_count];
        // 後ろの全ページに描くもの（描き始めるページ）。
        let mut repeating: Vec<(usize, &crate::Overlay)> = Vec::new();
        for &(n, o) in &overlays {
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
        let mut pages = Vec::with_capacity(page_count);
        for (page_no, mut items) in items_of.into_iter().enumerate() {
            let mut decorations = Vec::new();
            let (width, height) = geometry.page_size(used[page_no]);
            let (place, folio) = (geometry.place(page_no), geometry.folio(page_no));
            let mut regions = geometry.regions(page_no);
            regions.append(&mut note_regions[page_no]);
            let mut layers: Vec<(bool, usize, Option<String>, crate::Layer)> = Vec::new();
            if let (Some(place), Some(text_block), Some((pw, ph, pagination))) =
                (place, geometry.text_block(page_no), geometry.paper())
            {
                let mut canvas = Canvas::new(s, &faces, latin_ex, &mut decorations);
                let folios = canvas.folio_marks(
                    blank[page_no] || folio_hidden[page_no],
                    page_no,
                    place,
                    text_block,
                    (geometry.ja_size(), geometry.leading()),
                    pagination,
                );
                regions.extend(folios);
                let info = PageInfo {
                    index: page_no,
                    count: page_count,
                    place,
                    folio,
                    blank: blank[page_no],
                    folio_hidden: folio_hidden[page_no],
                    paper: (pw, ph),
                    regions: &regions,
                    direction: s.direction,
                    ja_size: geometry.ja_size(),
                    leading: geometry.leading(),
                    headings: &headings,
                };
                decorate.decorate(&info, &mut canvas);
                let (decor_layers, named_regions) = canvas.finish();
                layers.extend(decor_layers.into_iter().map(|(i, name, l)| (true, i, name, l)));
                regions.extend(named_regions.into_iter().map(|(n, r)| (Region::Named(n), r)));
            }
            // 文書の重ねて描くもの（本文の後ろに足す）。
            for o in &overlays_of[page_no] {
                let rect = match &o.anchor {
                    crate::Anchor::Region(r) => regions.iter().find(|(k, _)| k == r).map(|(_, rect)| *rect),
                    crate::Anchor::Object(name) => named.get(name.as_str()).map(|&(_, rect)| rect).or_else(|| {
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
                let len = |l| para::resolve_length(l, geometry.ja_size(), s.font_size, latin_ex);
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
            let color = page_fill[page_no].map(|f| palette.borrow_mut().fill(f, self.custom_colors.as_deref()));
            pages.push(Page { width, height, items, decorations, place, folio, regions, color });
        }
        let (colors, unresolved) = palette.take().finish();
        diagnostics.extend(unresolved.into_iter().map(|space| Diagnostic {
            kind: DiagnosticKind::Input,
            source: SourceSpan::default(),
            message: crate::Message::ColorUnresolved { space },
        }));
        Layout { pages, fonts, diagnostics, anchors, colors, specials: specials.finish() }
    }
}

/// 行 `set` の取る行数（行送りを広げるインラインの外部オブジェクトと振分けの行数の最大。なければ 1）と、
/// 字の行を行取りの中央に置くか（振分けが行数を決めるとき。そうでなければ最後の行）。
fn line_lines(para: &Para, p: &Paragraph, set: &SetLine, geometry: &Geometry) -> (u32, bool) {
    let units = &para.units[set.start..=set.last];
    let objects = units
        .iter()
        .filter_map(|u| match &p.inlines[u.inline as usize].kind {
            InlineKind::Object(o) if o.wrap == crate::ObjectWrap::Expand => Some(o.lines.max(1)),
            _ => None,
        })
        .chain(line_discs(para, p, set).flat_map(|(_, parts, d)| {
            d.objects.iter().filter_map(move |o| match &parts[o.part] {
                crate::DiscPart::Object(obj) => Some(obj.lines.max(1)),
                _ => None,
            })
        }))
        .max()
        .unwrap_or(1);
    let furiwake = para
        .furiwake
        .iter()
        .filter(|f| units.iter().any(|u| u.inline == f.inline))
        .map(|f| {
            f.lines.map_or_else(
                || (1..).find(|&n| geometry.block_extent(n as usize) >= f.extent).unwrap_or(1),
                |n| n.max(1),
            )
        })
        .max()
        .unwrap_or(0);
    if furiwake >= objects { (furiwake, true) } else { (objects, false) }
}

/// 行 `set` に組む任意の改行位置の形：行頭の `post`（前の行がそこで改行したとき）と、行末の `pre`（この行が
/// そこで改行するとき）。`pre` か、元の部分（[`crate::DiscPart`]）、組んだ形。
fn line_discs<'a>(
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

/// 確定した行の並び（ページに分ける前）。
enum Row<'a> {
    /// 段落の行（段落の番号）。
    Line(usize, SetLine),
    /// 段落の最初の何行か（本文を回り込ませる外部オブジェクトの行）。行 `j` は要素の先頭から `j + 1` 行目に置く。
    Lines(usize, Vec<SetLine>),
    /// 空き行一行。
    Blank,
    /// 見出し：行取りの領域の中央に見出しの行（`lines`）と、副題があれば副題（段落の番号と行）を置く。
    Heading { para: usize, lines: Vec<SetLine>, sub: Option<(usize, Vec<SetLine>)> },
    /// ブロックの外部オブジェクト。
    Object(&'a crate::BlockObject, Option<CaptionLines>),
}

/// 図版と一緒に配置するキャプションの行と、図版・キャプションの行送り方向の位置。
struct CaptionLines {
    para: usize,
    lines: Vec<SetLine>,
    caption_start: Sp,
    object_start: Sp,
}

/// 段落の種類。
#[derive(Clone, Copy)]
enum Kind<'a> {
    Body,
    Caption(&'a crate::BlockObject, usize),
    Heading(&'a Heading),
    /// 見出しの副題。
    Subtitle(&'a Heading),
    Quote(&'a Quote),
}

impl Kind<'_> {
    /// 段抜きの見出しか（段組のときだけ）。
    fn spans(self, geometry: &Geometry<'_>) -> bool {
        matches!(self, Kind::Heading(h) | Kind::Subtitle(h) if h.span == HeadingSpan::All) && geometry.columns() > 1
    }

    /// 本文に対する字の大きさの比（0 以下の指定は本文と同じ）。
    fn scale(self) -> Scaled {
        let size = match self {
            Kind::Body | Kind::Caption(..) => return Scaled::ONE,
            Kind::Heading(h) => h.size,
            Kind::Subtitle(h) => h.subtitle.as_ref().map_or(h.size, |s| s.size),
            Kind::Quote(q) => q.size,
        };
        if size.0 > 0 { size } else { Scaled::ONE }
    }
}

/// 引用の中の行間（[`Quote::leading`]）。
fn quote_leading(q: &Quote, s: &Settings, geometry: &Geometry<'_>, latin_ex: Sp) -> Sp {
    let scale = if q.size.0 > 0 { q.size } else { Scaled::ONE };
    match q.leading {
        Some(l) => {
            para::resolve_length(l, s.ja_font_size().scale(scale), s.font_size.scale(scale), latin_ex.scale(scale))
        }
        None => geometry.leading().scale(scale),
    }
}

/// ブロックの外部オブジェクトが天地の浮動体なら、版面の辺からのずれ（[`crate::FloatOffset`]）の行送り方向と行の
/// 方向の長さ。縦組では天地が行の方向、寄せる側が行送り方向。
fn float_offset(o: &crate::BlockObject, s: &crate::Settings, latin_ex: Sp) -> (Sp, Sp) {
    use crate::FloatArea::{Bottom, Top, TopOrBottom};
    let Some(f) = o.float.filter(|f| matches!(f.area, Top | Bottom | TopOrBottom)) else {
        return (Sp::ZERO, Sp::ZERO);
    };
    let r = |l| para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
    let (head, side) = (r(f.offset.head), r(f.offset.side));
    match s.direction {
        Direction::Yoko => (head, side),
        Direction::Tate => (side, head),
    }
}

/// 本文の段落の行が、文書全体最適化で行分割と行長を決め直せるか（回り込ませる行・タブのある段落・中扉の中の段落
/// でない）。決め直せない行は、回り込む浮動体の横に置かない（[`crate::page::Piece::adjustable`]）。
fn adjustable(para: &Para, in_title: bool) -> bool {
    para.run_around.is_none() && para.tabs.is_none() && !para.units.is_empty() && !in_title
}

/// 組んだ結果 `layout` のアンカーから、ページ参照の番号の字と位置に依存する文言を決めて `doc` に入れる。前と
/// 違うものがあれば `true`。参照先のないものは `missing` に（種類、名前）を足す。
fn resolve_refs(doc: &mut Document, layout: &Layout, missing: &mut Vec<(crate::ReferenceKind, String)>) -> bool {
    let find = |name: &str| layout.anchors.iter().find(|a| a.name == name);
    let spread = |page: usize| layout.pages.get(page).and_then(|p| p.place).map_or(page, |p| p.number as usize / 2);
    let mut changed = false;
    visit_inlines(doc, &mut |k, _| {
        let text = match k {
            InlineKind::PageRef(r) => match find(&r.name) {
                Some(a) => match (&r.format, a.folio) {
                    (Some(format), folio) => {
                        let (before, number, after) =
                            crate::format_number(format, folio.map_or(a.page as u32 + 1, |f| f.number));
                        format!("{before}{number}{after}")
                    }
                    (None, Some(f)) => f.label(),
                    (None, None) => (a.page + 1).to_string(),
                },
                None => {
                    missing.push((crate::ReferenceKind::Page, r.name.clone()));
                    "??".into()
                }
            },
            InlineKind::PlaceRef(r) => match (find(&r.name), find(&r.target)) {
                (Some(at), Some(t)) => {
                    let ahead = (t.page, t.offset) < (at.page, at.offset);
                    let pick = |near: &Option<String>, far: &Option<String>, page: &String| {
                        near.as_ref().or(far.as_ref()).unwrap_or(page).clone()
                    };
                    if t.page == at.page {
                        if t.offset < at.offset { r.before.clone() } else { r.after.clone() }
                    } else if spread(t.page) == spread(at.page) {
                        if ahead {
                            pick(&r.spread_before, &r.earlier, &r.before)
                        } else {
                            pick(&r.spread_after, &r.later, &r.after)
                        }
                    } else if ahead {
                        pick(&r.earlier, &None, &r.before)
                    } else {
                        pick(&r.later, &None, &r.after)
                    }
                }
                (_, None) => {
                    missing.push((crate::ReferenceKind::Place, r.target.clone()));
                    r.after.clone()
                }
                (None, Some(_)) => r.after.clone(),
            },
            _ => return,
        };
        let slot = match k {
            InlineKind::PageRef(r) => &mut r.text,
            InlineKind::PlaceRef(r) => &mut r.text,
            _ => return,
        };
        if slot.as_ref() != Some(&text) {
            changed = true;
            *slot = Some(text);
        }
    });
    changed
}

/// 文書のページ参照の番号の字と位置に依存する文言（[`visit_inlines`] の順）。
fn ref_texts(doc: &mut Document) -> Vec<Option<String>> {
    let mut texts = Vec::new();
    visit_inlines(doc, &mut |k, _| match k {
        InlineKind::PageRef(r) => texts.push(r.text.clone()),
        InlineKind::PlaceRef(r) => texts.push(r.text.clone()),
        _ => {}
    });
    texts
}

/// 解決していないページ参照があるか（[`visit_inlines`] と同じ範囲を、書き換えずに調べる）。
fn has_unresolved_refs(doc: &Document) -> bool {
    any_inline(doc, &|k| {
        matches!(k, InlineKind::PlaceRef(_)) || matches!(k, InlineKind::PageRef(r) if r.text.is_none())
    })
}

pub(crate) fn any_inline(doc: &Document, test: &dyn Fn(&InlineKind) -> bool) -> bool {
    fn para(p: &Paragraph, test: &dyn Fn(&InlineKind) -> bool) -> bool {
        p.inlines
            .iter()
            .any(|i| test(&i.kind) || matches!(&i.kind, InlineKind::Note(n) if n.body.iter().any(|p| para(p,test))))
    }
    let check = |p: &Paragraph| para(p, test);
    let object = |o: &crate::BlockObject| o.caption.as_ref().is_some_and(|c| check(&c.paragraph));
    doc.blocks.iter().any(|b| match b {
        Block::Paragraph(p) => check(p),
        Block::Heading(h) => h.paragraphs().any(check),
        Block::Quote(q) => q.paragraphs.iter().any(check),
        Block::Object(o) => object(o),
        Block::TitlePage(t) => t.content.iter().any(|item| match item {
            crate::TitleItem::Heading(h) => h.paragraphs().any(check),
            crate::TitleItem::Paragraph(p) => check(p),
            crate::TitleItem::Object(o) => object(o),
            _ => false,
        }),
        _ => false,
    })
}

/// 文書のすべてのインライン要素（見出し・副題・引用・扉・注の本文の中も）を `f` に渡す。
pub(crate) fn visit_inlines(doc: &mut Document, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
    fn para(p: &mut Paragraph, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
        for i in &mut p.inlines {
            if let InlineKind::Note(n) = &mut i.kind {
                for q in &mut n.body {
                    para(q, f);
                }
            }
            f(&mut i.kind, i.source);
        }
    }
    fn heading(h: &mut Heading, f: &mut dyn FnMut(&mut InlineKind, SourceSpan)) {
        para(&mut h.paragraph, f);
        if let Some(sub) = &mut h.subtitle {
            para(&mut sub.paragraph, f);
        }
    }
    for b in &mut doc.blocks {
        match b {
            Block::Object(o) => {
                if let Some(c) = &mut o.caption {
                    para(&mut c.paragraph, f);
                }
            }
            Block::Paragraph(p) => para(p, f),
            Block::Heading(h) => heading(h, f),
            Block::Quote(q) => q.paragraphs.iter_mut().for_each(|p| para(p, f)),
            Block::TitlePage(t) => {
                for item in &mut t.content {
                    match item {
                        crate::TitleItem::Heading(h) => heading(h, f),
                        crate::TitleItem::Object(o) => {
                            if let Some(c) = &mut o.caption {
                                para(&mut c.paragraph, f);
                            }
                        }
                        crate::TitleItem::Paragraph(p) => para(p, f),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// 脚注の領域（[`crate::page::Footnotes`]）。`size` は脚注の字の大きさと行間。
fn footnotes<'a>(
    of_piece: &'a [Vec<usize>],
    lines: &'a [usize],
    tight_lines: &'a [Option<usize>],
    (extent, leading): (Sp, Sp),
    direction: Direction,
) -> crate::page::Footnotes<'a> {
    crate::page::Footnotes {
        of_piece,
        lines,
        tight_lines,
        extent,
        leading,
        // 表罫（0.1 mm）。罫と脚注の間は、脚注の行間よりやや広く（1.5 倍）。
        rule: Sp(18647),
        rule_gap: leading.scale(Scaled(65536 * 3 / 2)),
        spread: direction == Direction::Tate,
    }
}

/// 文書全体最適化の入力（[`Engine::compile_plan`]）：一度組んだ要素の並びと、組むのに使った値。
struct CompileInput<'a, 'd> {
    geometry: &'a Geometry<'a>,
    keep_at_verso: bool,
    foot_lines: &'a [usize],
    tight_lines: &'a [Option<usize>],
    foot_size: Sp,
    foot_leading: Sp,
    direction: Direction,
    rows: &'a [Row<'d>],
    pieces: &'a [Piece],
    piece_notes: &'a [Vec<usize>],
    paragraphs: &'a [(&'d Paragraph, Kind<'d>, Option<usize>)],
    keys: &'a [(u128, u128)],
    shapes: &'a [(Sp, Sp)],
    fixed_paras: &'a [usize],
    notes: &'a crate::notes::Prepared<'a>,
    body: Piece,
    choices: crate::compile::Choices,
    figure_lines: Option<crate::FigureLines>,
}

impl Engine {
    /// 文書全体最適化：本文の段落（行分割を決め直せるもの）の改行の位置と、要素ごとの送りの指定を決める。
    fn compile_plan(&self, inp: &CompileInput<'_, '_>) -> (HashMap<usize, Vec<crate::compile::LineEnd>>, Vec<bool>) {
        let foot = footnotes(
            inp.piece_notes,
            inp.foot_lines,
            inp.tight_lines,
            (inp.foot_size, inp.foot_leading),
            inp.direction,
        );
        let figure_lines = inp.figure_lines.map_or(0, |f| f.lines);
        let para_of = |i: usize| &self.paras[&inp.keys[i].0].value;
        let (refs, para_marks, object_target) = ref_tables(inp, &para_of);
        let marks_in = |i: usize, sets: &mut dyn Iterator<Item = (usize, usize)>| -> Vec<Mark> {
            let Some(ms) = para_marks.get(&i) else { return Vec::new() };
            let ranges: Vec<_> = sets.collect();
            ms.iter().filter(|(u, _)| ranges.iter().any(|&(a, b)| (a..=b).contains(u))).map(|&(_, m)| m).collect()
        };
        let row_marks = |row: &Row<'_>| -> Vec<Mark> {
            match row {
                Row::Line(i, set) => marks_in(*i, &mut std::iter::once((set.start, set.last))),
                Row::Lines(i, sets) => marks_in(*i, &mut sets.iter().map(|s| (s.start, s.last))),
                Row::Heading { para, lines, sub } => {
                    let mut m = marks_in(*para, &mut lines.iter().map(|s| (s.start, s.last)));
                    if let Some((j, sl)) = sub {
                        m.extend(marks_in(*j, &mut sl.iter().map(|s| (s.start, s.last))));
                    }
                    m
                }
                Row::Object(_, Some(c)) => marks_in(c.para, &mut c.lines.iter().map(|s| (s.start, s.last))),
                Row::Blank | Row::Object(_, None) => Vec::new(),
            }
        };
        let mut cx = crate::page::FlowCtx {
            g: inp.geometry,
            foot: &foot,
            keep_at_verso: inp.keep_at_verso,
            figure_lines,
            refs: &refs,
            dangling: self.penalties.dangling,
        };
        let eligible = |i: usize| {
            matches!(inp.paragraphs[i].1, Kind::Body) && adjustable(para_of(i), inp.fixed_paras.contains(&i))
        };
        let mut elems: Vec<crate::compile::Elem<'_>> = Vec::new();
        let mut para_index: Vec<usize> = Vec::new();
        let mut n = 0;
        while n < inp.pieces.len() {
            let i = match &inp.rows[n] {
                Row::Line(i, _) if eligible(*i) => *i,
                _ => {
                    let mut piece = inp.pieces[n];
                    if let Row::Object(o, _) = &inp.rows[n] {
                        piece.target = object_target(o);
                    }
                    let marks = row_marks(&inp.rows[n]);
                    elems.push(crate::compile::Elem::Fixed { index: n, piece, marks });
                    para_index.push(usize::MAX);
                    n += 1;
                    continue;
                }
            };
            let first = inp.pieces[n];
            while matches!(&inp.rows.get(n), Some(Row::Line(j, _)) if *j == i) {
                n += 1;
            }
            let (para, p, measure) = (para_of(i), inp.paragraphs[i].0, inp.shapes[i].0);
            let ids = inp.paragraphs[i].2.map_or(&[][..], |k| inp.notes.footnote_ids(k));
            let (geometry, body) = (inp.geometry, inp.body);
            let own_marks = para_marks.get(&i).cloned().unwrap_or_default();
            let line = move |start: usize, last: usize, measure: Sp| {
                let marks = own_marks.iter().filter(|(u, _)| (start..=last).contains(u)).map(|&(_, m)| m).collect();
                let set = line::set_line(para, start, last, measure);
                let extent = geometry.block_extent(line_lines(para, p, &set, geometry).0 as usize);
                let notes = ids
                    .iter()
                    .zip(&para.note_units)
                    .filter_map(|(id, &u)| id.filter(|_| (start..=last).contains(&(u as usize))))
                    .collect();
                (Piece { extent, adjustable: true, ..body }, notes, marks)
            };
            elems.push(crate::compile::Elem::Para(crate::compile::ParaElem {
                para,
                measure,
                line: Box::new(line),
                first,
                optimal: self.breaks[&inp.keys[i].1].value.clone(),
            }));
            para_index.push(i);
        }
        let figure_penalty = inp.figure_lines.map_or(0, |f| f.penalty);
        // 参照の費用を満たす組み方がなければ、参照の費用を除いて解き直す。
        let plan = match crate::compile::solve(&cx, &elems, &self.penalties, figure_penalty, inp.choices) {
            Some(plan) => plan,
            None => {
                cx.refs = &[];
                crate::compile::solve(&cx, &elems, &self.penalties, figure_penalty, inp.choices)
                    .expect("参照の費用がなければ組み方は必ずある")
            }
        };
        let ends = plan.ends.into_iter().map(|(k, ends)| (para_index[k], ends)).collect();
        (ends, plan.push)
    }
}

/// 参照の費用の表：参照（[`crate::Reference`]）ごとの [`RefSpec`]、段落の番号ごとの、参照の端の印と単位の位置、
/// ブロックの外部オブジェクトの参照先の番号。参照先は、参照の参照先の名前を、文書中に現れる順に番号にしたもの。
/// 文書にない名前への参照は数えない。
#[allow(clippy::type_complexity)]
fn ref_tables<'p>(
    inp: &CompileInput<'_, 'p>,
    para_of: &dyn Fn(usize) -> &'p crate::para::Para,
) -> (Vec<RefSpec>, HashMap<usize, Vec<(usize, Mark)>>, impl Fn(&crate::BlockObject) -> Option<u16> + 'p) {
    let kinds = |i: usize| {
        let (p, para) = (inp.paragraphs[i].0, para_of(i));
        para.anchors.iter().map(move |&(idx, u)| (&p.inlines[idx as usize].kind, u))
    };
    // 文書にある参照先の名前（アンカー・位置に依存する文言・名前の付いたオブジェクト）。
    let mut defined: HashSet<&str> = HashSet::new();
    for i in 0..inp.paragraphs.len() {
        for (k, _) in kinds(i) {
            match k {
                InlineKind::Anchor(name) => _ = defined.insert(name),
                InlineKind::PlaceRef(r) => _ = defined.insert(&r.name),
                _ => {}
            }
        }
    }
    for row in inp.rows {
        if let Row::Object(o, _) = row
            && let Some(name) = &o.object.name
        {
            defined.insert(name);
        }
    }
    let mut names: Vec<String> = Vec::new();
    let mut refs = Vec::new();
    let mut marks: HashMap<usize, Vec<(usize, Mark)>> = HashMap::new();
    for i in 0..inp.paragraphs.len() {
        for (k, u) in kinds(i) {
            let InlineKind::Reference(r) = k else { continue };
            if !defined.contains(r.target.as_str()) || refs.len() >= usize::from(u16::MAX) {
                continue;
            }
            let target = names.iter().position(|n| *n == r.target).unwrap_or_else(|| {
                names.push(r.target.clone());
                names.len() - 1
            }) as u16;
            let window = r.by_spread.len().saturating_sub(1) / 2;
            let mut by_spread = r.by_spread.clone();
            by_spread.resize(2 * window + 1, 0);
            marks.entry(i).or_default().push((u, Mark::From(refs.len() as u16)));
            refs.push(RefSpec { target, by_spread, window, side: r.side });
        }
    }
    let id = move |name: &str| names.iter().position(|n| n == name).map(|t| t as u16);
    for i in 0..inp.paragraphs.len() {
        for (k, u) in kinds(i) {
            let name = match k {
                InlineKind::Anchor(name) => name,
                InlineKind::PlaceRef(r) => &r.name,
                _ => continue,
            };
            if let Some(t) = id(name) {
                marks.entry(i).or_default().push((u, Mark::To(t)));
            }
        }
    }
    let object_target = move |o: &crate::BlockObject| o.object.name.as_deref().and_then(&id);
    (refs, marks, object_target)
}

/// 同行見出しのブロックの番号ごとの、組む段落と、すぐ後ろの段落と一つにしたか。段落は、見出しの文字列（字の
/// 大きさを見出しの大きさにする）、本文の字の大きさの全角の空き、後ろの段落の要素の順で、後ろの段落の整形を使う。
///
/// 窓見出し（`cut_ins` にあるもの）の段落は、見出しの領域と本文との空きの幅の、回り込ませる外部オブジェクト
/// （鍵は空。表示リストを作るときに見出しの行に替える）、後ろの段落の要素の順で、先頭行の字下げは本文の字の
/// 大きさの二分。
fn run_in_paragraphs(doc: &Document, cut_ins: &HashMap<usize, CutIn>) -> HashMap<usize, (Paragraph, bool)> {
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
struct CutIn {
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

/// 窓見出しを組む（[`HeadingForm::CutIn`]）。
fn cut_in(h: &Heading, s: &Settings, faces: &Fonts<'_>) -> CutIn {
    let scale = Kind::Heading(h).scale();
    let mut paragraph = h.paragraph.clone();
    paragraph.style.align = crate::Align::Start;
    paragraph.style.first_indent = Some(Length::Abs(Sp::ZERO));
    let cx = Ctx {
        fonts: faces.view(),
        direction: s.direction,
        ja_size: s.ja_font_size().scale(scale),
        latin_size: s.font_size.scale(scale),
        rules: Rules { indent: Length::Abs(Sp::ZERO), ..s.rules },
        notes: &s.notes,
        numbers: &[],
        heading_punctuation: h.punctuation,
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
fn heading_stack(s: &Settings, h: &Heading, main: usize, sub: Option<(usize, Option<Sp>)>) -> (Vec<(Sp, Sp)>, Sp) {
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

impl Emit<'_> {
    /// 書式の字の塗りと輪郭の線。
    fn paints(&self, style: &crate::InlineStyle) -> (Option<crate::Paint>, Option<(crate::Paint, Sp)>) {
        let Some(c) = &self.colors else { return (None, None) };
        let mut palette = c.palette.borrow_mut();
        let fill = style.fill.as_ref().map(|f| palette.fill(f, c.custom));
        let stroke = style.stroke.as_ref().map(|s| palette.stroke(s, (c.resolve)(s.width), c.custom));
        (fill, stroke)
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
            (set.positions[set.last - set.start] + u.width, u.inline, para.hyphen_glyphs.clone())
        });
        let head_disc = set.start.checked_sub(1).and_then(|k| para.seams[k].disc).map(|d| &para.discs[d as usize]);
        let head = head_disc.map(|d| {
            let u = &para.units[set.start];
            (set.positions[0] - d.post.width, u.inline, d.post.glyphs.clone())
        });
        let boxes = head
            .into_iter()
            .chain(para.units[set.start..=set.last].iter().enumerate().map(|(n, u)| {
                let glyphs = match end_disc {
                    Some(d) if set.start + n == set.last => d.pre.glyphs.clone(),
                    _ => u.glyphs.clone(),
                };
                (set.positions[n], u.inline, glyphs)
            }))
            .chain(tail);
        // 字形の並びは、行の中で、同じインライン要素の字形をまとめる。本文の並びは読む順を保つため、直前の
        // 本文の並びにだけ続ける。ルビ・圏点などは、同じ要素の開いている並びならどれに続けてもよい。
        let mut open: Vec<GlyphRun> = Vec::new();
        let mut last_text: Option<usize> = None;
        // 直前の本文の字がダッシュなら、その墨の枠（続くダッシュとの間を罫で埋めるため）。
        let mut dash: Option<[Sp; 4]> = None;
        let mut rules = Vec::new();
        for (pos, inline, glyph_range) in boxes {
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

/// 行の並びの元。
enum Slot<'a> {
    /// 段落（`paragraphs` の番号）。
    Para(usize),
    /// 中扉の中身の始まりと終わり。
    TitleStart,
    TitleEnd(&'a crate::TitlePage),
    /// 次の要素のページにノンブルを置かない。
    NoFolio,
    PageColor(Option<&'a crate::Fill>),
    /// 浮動体の強制排出（次の要素の前）。
    FloatBarrier,
    /// 分割禁止のまとまりの始まりと終わり。
    /// 組版のエンジンが足したもの（短いコードブロック）なら真。入れ子でも診断を返さない。
    KeepStart(bool),
    KeepEnd,
    /// 後ろの全ページに描く重ねて描くものの終わり（名前）。
    OverlayEnd(&'a str),
    /// 重ねて描くもの（次の要素のページ）。
    Overlay(&'a crate::Overlay),
    /// ブロックの外部オブジェクト。
    Object(&'a crate::BlockObject, Option<usize>),
    /// 空き行の数。
    Blank(u32),
    /// 改ページ。
    Break(PageBreak),
}

impl<'a> Slot<'a> {
    fn object(
        o: &'a crate::BlockObject,
        paragraphs: &mut Vec<(&'a Paragraph, Kind<'a>, Option<usize>)>,
        next_note: &mut usize,
    ) -> Self {
        let caption = o.caption.as_ref().map(|c| {
            let i = paragraphs.len();
            paragraphs.push((&c.paragraph, Kind::Caption(o, *next_note), None));
            *next_note += 1;
            i
        });
        Self::Object(o, caption)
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

/// 中間表現を決める設定の鍵。
fn context_key(s: &Settings) -> u128 {
    let mut h = Xxh3::new();
    s.direction.hash(&mut h);
    s.fonts.ja.id().hash(&mut h);
    s.fonts.latin.id().hash(&mut h);
    for (k, list) in [&s.fonts.overrides, &s.fonts.fallback].into_iter().enumerate() {
        k.hash(&mut h);
        list.len().hash(&mut h);
        for r in list {
            r.font.id().hash(&mut h);
            r.chars.hash(&mut h);
        }
    }
    s.fonts.faces.len().hash(&mut h);
    for f in &s.fonts.faces {
        (&f.family, f.weight, f.width, f.shape, f.script, f.font.id()).hash(&mut h);
    }
    s.fonts.links.hash(&mut h);
    s.font_size.hash(&mut h);
    s.ja_font_scale.hash(&mut h);
    s.rules.hash(&mut h);
    s.notes.hash(&mut h);
    h.digest128()
}

/// 段落（見出しの文字列も）の中間表現の鍵。原稿の範囲（`source`）は含めない。
/// 注は種類だけを含め（本文は段落の組み方に影響しない）、番号（`numbers`）を含める。
fn paragraph_key(
    p: &Paragraph,
    ctx: u128,
    scale: Scaled,
    heading: Option<crate::HeadingPunctuation>,
    numbers: &[u32],
) -> u128 {
    let mut h = Xxh3::new();
    ctx.hash(&mut h);
    scale.hash(&mut h);
    heading.hash(&mut h);
    p.style.hash(&mut h);
    for i in &p.inlines {
        match &i.kind {
            InlineKind::Note(n) => n.kind.hash(&mut h),
            kind => kind.hash(&mut h),
        }
        i.style.hash(&mut h);
    }
    numbers.hash(&mut h);
    h.digest128()
}

fn break_key(para: u128, measure: Sp, method: Method) -> u128 {
    let mut h = Xxh3::new();
    para.hash(&mut h);
    measure.hash(&mut h);
    method.hash(&mut h);
    h.digest128()
}
