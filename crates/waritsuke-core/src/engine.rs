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

mod emit;
mod flow;
mod heading;
mod output;
mod plan;
mod refs;
mod sequence;
mod table;

pub(crate) use emit::{Emit, EmitColors};
use flow::{FootArea, Overrides};
pub(crate) use refs::{any_inline, visit_inlines};
use refs::{has_unresolved_refs, ref_texts, resolve_refs};
use sequence::{Derived, Kind, Sequence, Source};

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
    /// 目次・索引の作り方（[`Engine::set_generate`]）。`None` は既定の作り方。
    generate: Option<Box<dyn crate::Generate + Send + Sync>>,
    formulas: Option<Box<dyn crate::Formulas + Send + Sync>>,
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

    /// 目次（[`crate::Block::Contents`]）・索引（[`crate::Block::Index`]）の作り方を決める（[`crate::Generate`]）。
    /// 作ったブロックは組む前に文書に入るので、作り方を替えれば次の組版から組み方が変わる。
    pub fn set_generate(&mut self, generate: impl crate::Generate + Send + Sync + 'static) {
        self.generate = Some(Box::new(generate));
    }

    /// 行中の数式の組み手を指定する。
    pub fn set_formulas(&mut self, f: impl crate::Formulas + Send + Sync + 'static) {
        self.formulas = Some(Box::new(f));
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
        if crate::generate::needed(&doc) {
            let generate: &dyn crate::Generate = match &self.generate {
                Some(g) => g.as_ref(),
                None => &crate::generate::Defaults,
            };
            crate::generate::expand(doc.to_mut(), generate);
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

    /// 文書を一度組む：段落を並べ（[`Sequence`]）、段落を組み（キャッシュ）、行を確定して要素に積み（[`flow`]。
    /// 文書全体最適化と回り込む浮動体のあるプレビューでは、決めた行分割と送りで積み直す）、ページに分け、表示
    /// リストとページを作る（[`output`]）。
    fn layout_once(&mut self, doc: &Document, mode: Mode, decorate: &dyn Decorate) -> Layout {
        self.generation += 1;
        let s = &doc.settings;
        let mut diagnostics = Vec::new();
        let fonts = self.load_faces(s, &mut diagnostics);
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
        let latin_ex = latin.to_sp(latin.x_height(), s.font_size);
        // 並列注の領域は、ページありのモードで、文書にその種類の注があるときだけ取る（文書の全体で一つ）。
        let parallel_kinds = match s.page.mode {
            crate::PageMode::Paged { .. } => crate::notes::parallel_kinds(doc),
            crate::PageMode::Unpaged => Vec::new(),
        };
        let geometry = Geometry::new(s, latin_ex, &parallel_kinds);
        if let Some(msg) = geometry.check() {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::Settings,
                source: SourceSpan::default(),
                message: msg,
            });
        }
        let resolve = |l| para::resolve_length(l, s.ja_font_size(), s.font_size, latin_ex);
        let formulas = self.formulas.as_deref().map(|f| f as &dyn crate::Formulas);
        let (derived, specials) = Derived::new(doc, &faces, formulas, geometry.measure(), resolve, &mut diagnostics);
        let paged = matches!(s.page.mode, crate::PageMode::Paged { .. });
        let seq = Sequence::new(doc, &derived, !paged);
        let mut shapes: Vec<(Sp, Sp)> = seq.sources.iter().map(|src| src.shape(s, &geometry, resolve)).collect();
        let para_keys =
            cache_paras((&mut self.paras, self.generation), s, formulas, &faces, &derived.notes, &seq.sources);
        // 表の列の幅を、段落の中間表現から決める（表の中の段落の行長が決まる）。
        let mut wraps = vec![true; seq.sources.len()];
        // 自然な幅と最小の幅は内側の表から、列の幅は外側の表から決める（入れ子の表は包む表より前に並ぶ）。
        let columns: Vec<table::Columns> = {
            let paras: Vec<&Para> = para_keys.iter().map(|k| &self.paras[k].value).collect();
            let mut needs = Vec::with_capacity(seq.tables.len());
            for t in &seq.tables {
                let n = table::Needs::new(t, &seq.sources, &paras, s, latin_ex, &needs);
                needs.push(n);
            }
            let mut avails: Vec<Option<Sp>> = vec![None; seq.tables.len()];
            let mut columns: Vec<Option<table::Columns>> = (0..seq.tables.len()).map(|_| None).collect();
            for (k, n) in needs.into_iter().enumerate().rev() {
                let t = &seq.tables[k];
                // 本文の中の表は、段の行長（本文と組方向が違えば段の行送り方向の大きさ）を使える。
                // 引用の中の表は、引用の字下げ・字上げの間を使える。
                let nested = t.nest.map_or(Sp::ZERO, |n| n.start + n.end);
                let avail = avails[k].unwrap_or(if t.direction == s.direction {
                    geometry.measure() - nested
                } else {
                    geometry.capacity()
                });
                columns[k] = Some(table::Columns::new(
                    t,
                    n,
                    avail,
                    &seq.sources,
                    &paras,
                    s,
                    latin_ex,
                    (&mut shapes, &mut wraps, &mut avails),
                    &mut diagnostics,
                ));
            }
            columns.into_iter().map(|c| c.expect("どの表も決めた")).collect()
        };
        let break_keys = cache_breaks(
            (&self.paras, &mut self.breaks, self.generation),
            s,
            mode,
            &seq.sources,
            (&para_keys, &shapes, &wraps),
        );
        let entries: Vec<Entry<'_>> = seq
            .sources
            .iter()
            .zip(&shapes)
            .zip(para_keys.iter().zip(&break_keys))
            .map(|((&source, &(measure, indent)), (key, bkey))| Entry {
                source,
                para: &self.paras[key].value,
                breaks: &self.breaks[bkey].value,
                measure,
                indent,
            })
            .collect();
        let notes = &derived.notes;
        let tables: Vec<table::TableLayout<'_>> = {
            let cx = Cx { s, geometry: &geometry, latin_ex, entries: &entries, notes, tables: &[] };
            let mut tables = Vec::with_capacity(seq.tables.len());
            for (k, (t, c)) in seq.tables.iter().zip(columns).enumerate() {
                let layout = table::TableLayout::new(&cx, k, t, c, &tables, &mut diagnostics);
                tables.push(layout);
            }
            tables
        };
        let cx = Cx { s, geometry: &geometry, latin_ex, entries: &entries, notes, tables: &tables };

        let mut foot_diagnostics = Vec::new();
        let foot = FootArea::new(&cx, &seq.foot_paras, &mut foot_diagnostics);
        let keep_at_verso = s.direction == Direction::Tate && s.rules.heading.keep_at_even_page_end;
        let diagnostics_mark = diagnostics.len();
        let mut stacked = flow::stack(&cx, &seq, mode, &Overrides::new(), &mut diagnostics);
        // 文書全体最適化（コンパイルの方式）：一度積んだ要素の並びから、本文の段落の行分割と段への送りを決め、
        // それで積み直す。行長を変える浮動体（回り込み）のある文書は、プレビューも行と割り付けを一緒に決める
        // （選択肢は一通り）。
        let wraps = paged && stacked.flow.pieces().iter().any(|p| p.float.is_some_and(|f| f.wraps(s.direction)));
        let choices = match (matches!(mode, Mode::Compile) && paged, wraps) {
            (true, _) => Some(crate::compile::Choices::All),
            (false, true) => Some(crate::compile::Choices::Preview),
            (false, false) => None,
        };
        if let Some(choices) = choices {
            let (ends, push) = self.compile_plan(&cx, &foot, &stacked, keep_at_verso, choices);
            diagnostics.truncate(diagnostics_mark);
            stacked = flow::stack(&cx, &seq, mode, &ends, &mut diagnostics);
            stacked.flow.set_push(push);
        }
        diagnostics.append(&mut foot_diagnostics);

        // ページ（区画）に分ける：要素ごとに、ページと版面の中の位置を決める。
        let foot_spec = foot.footnotes(stacked.flow.notes(), s.direction);
        let paginated = geometry.paginate(stacked.flow.pieces(), keep_at_verso, &foot_spec);
        let placed = &paginated.placed;
        let parallel = output::parallel_lines(&cx, &parallel_kinds, &foot, stacked.flow.notes(), placed);
        let marks = output::PageMarks::new(&cx, &stacked, &paginated, &parallel, foot.size);
        let anchors = output::anchors(&cx, stacked.flow.rows(), placed, &marks);
        geometry.set_sections(marks.used.clone());

        // 表示リストを作る。
        let palette = std::cell::RefCell::new(crate::color::Palette::default());
        let resolve_width = |l| para::resolve_length(l, geometry.ja_size(), s.font_size, latin_ex);
        let emit = Emit {
            direction: s.direction,
            connect_dashes: s.rules.connect_dashes,
            fonts: &faces,
            pitch: geometry.block_extent(2) - geometry.ja_size(),
            colors: Some(EmitColors {
                palette: &palette,
                custom: self.custom_colors.as_deref(),
                resolve: &resolve_width,
            }),
            specials: Some(&specials),
        };
        let mut body = output::emit_body(&cx, &seq, &stacked, placed, &emit, marks.count, &mut diagnostics);
        output::emit_notes(&cx, &emit, &foot, foot_spec.rule, &paginated, &parallel, &mut body);
        let overlays_of = output::overlay_pages(&stacked, &body.named, placed, &marks, &mut diagnostics);
        let pages = output::pages(&cx, &emit, body, &overlays_of, &marks, decorate, &mut diagnostics);
        let (colors, unresolved) = palette.take().finish();
        diagnostics.extend(unresolved.into_iter().map(|space| Diagnostic {
            kind: DiagnosticKind::Input,
            source: SourceSpan::default(),
            message: crate::Message::ColorUnresolved { space },
        }));
        Layout { pages, fonts, diagnostics, anchors, colors, specials: specials.finish() }
    }

    /// 文書のフォント（重複を除く。上書き・代替のフォントも、使ったかによらず全部）を読み、この文書で使わない
    /// フォントを捨てる。読めないフォントがあれば診断を足す。
    fn load_faces(&mut self, s: &Settings, diagnostics: &mut Vec<Diagnostic>) -> Vec<crate::FontData> {
        let mut fonts: Vec<crate::FontData> = Vec::new();
        let set = &s.fonts;
        let all = [&set.ja, &set.latin]
            .into_iter()
            .chain(set.overrides.iter().chain(&set.fallback).map(|r| &r.font))
            .chain(&set.math)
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
        self.faces.retain(|id, _| fonts.iter().any(|f| f.id() == *id));
        fonts
    }
}

/// 段落ごとに、中間表現を（キャッシュ `paras` から、なければ作って）得て、キャッシュの鍵を返す。世代
/// `generation` に使ったものとして印を付け、使わなかったものを捨てる。
fn cache_paras(
    (paras, generation): (&mut HashMap<u128, Cached<Para>>, u64),
    s: &Settings,
    formulas: Option<&dyn crate::Formulas>,
    faces: &Fonts<'_>,
    notes: &crate::notes::Prepared<'_>,
    sources: &[Source<'_>],
) -> Vec<u128> {
    let ctx_key = context_key(s, formulas);
    let mut keys = Vec::with_capacity(sources.len());
    for src in sources {
        let scale = src.kind.scale();
        // 表の中の段落：組方向とそろえを替え、本文の段落の字下げを使わない。
        let cell = match src.kind {
            Kind::Cell(c) => Some((c.direction, c.align)),
            _ => None,
        };
        let heading = match src.kind {
            Kind::Heading(h) | Kind::Subtitle(h) => Some(h.punctuation),
            _ => None,
        };
        let numbers = match src.kind {
            Kind::Caption(_, k) => notes.numbers(k),
            Kind::Cell(c) => c.numbers,
            _ => src.doc_para.map_or(&[][..], |k| notes.numbers(k)),
        };
        let key = paragraph_key(src.paragraph, ctx_key, scale, heading, numbers, cell);
        let entry = paras.entry(key).or_insert_with(|| {
            // 見出しは字の大きさを変え、本文の段落の字下げを使わない。
            let rules = if heading.is_some() || cell.is_some() {
                Rules { indent: Length::Abs(Sp::ZERO), ..s.rules }
            } else {
                s.rules
            };
            let cx = Ctx {
                formulas,
                math: s.fonts.math.as_ref(),
                fonts: faces.view(),
                direction: cell.map_or(s.direction, |c| c.0),
                ja_size: s.ja_font_size().scale(scale),
                latin_size: s.font_size.scale(scale),
                rules,
                notes: &s.notes,
                numbers,
                heading_punctuation: heading.unwrap_or_default(),
                role: crate::TextRole::Plain,
            };
            let mut value = para::build(src.paragraph, &cx);
            if let Some((_, Some(align))) = cell {
                value.align = align;
            }
            Cached { value, used: generation }
        });
        entry.used = generation;
        keys.push(key);
    }
    paras.retain(|_, c| c.used == generation);
    keys
}

/// 段落ごとに、行分割を（キャッシュ `breaks` から、なければ作って）得て、キャッシュの鍵を返す。段落は中間表現の
/// 鍵と行長・行頭の下げ（`shapes`）と、折り返すか（`wraps`。折り返さない段落は強制改行だけで分ける）で決まる。
type BreakCaches<'c> = (&'c HashMap<u128, Cached<Para>>, &'c mut HashMap<u128, Cached<Vec<usize>>>, u64);

fn cache_breaks(
    (paras, breaks, generation): BreakCaches<'_>,
    s: &Settings,
    mode: Mode,
    sources: &[Source<'_>],
    (keys, shapes, wraps): (&[u128], &[(Sp, Sp)], &[bool]),
) -> Vec<u128> {
    let mut out = Vec::with_capacity(sources.len());
    for (((src, &key), &(measure, _)), &wrap) in sources.iter().zip(keys).zip(shapes).zip(wraps) {
        let para = &paras[&key].value;
        let method = match mode {
            Mode::Preview { focus } if focus.is_some() && focus == src.doc_para => match s.focus_breaking {
                LineBreaking::Greedy => Method::Greedy,
                LineBreaking::Optimal => Method::Optimal,
            },
            Mode::Preview { .. } | Mode::Compile => Method::Optimal,
        };
        let bkey = break_key(key, if wrap { measure } else { Sp(-1) }, method);
        if let std::collections::hash_map::Entry::Vacant(e) = breaks.entry(bkey) {
            let ends = if wrap { line::break_lines(para, measure, method) } else { line::forced_ends(para) };
            e.insert(Cached { value: ends, used: generation });
        }
        breaks.get_mut(&bkey).expect("入れた").used = generation;
        out.push(bkey);
    }
    breaks.retain(|_, c| c.used == generation);
    out
}

/// 組む段落の一つと、その中間表現・最適な行分割（キャッシュから）・行長と行頭の字下げ。段落の番号（添え字）は
/// [`Sequence::sources`] と同じ。
struct Entry<'a> {
    source: Source<'a>,
    para: &'a Para,
    breaks: &'a [usize],
    measure: Sp,
    indent: Sp,
}

/// 段落を組んだ後の、行の確定・積み上げ・表示リストに共通の値。
struct Cx<'a> {
    s: &'a Settings,
    geometry: &'a Geometry<'a>,
    /// 欧文のフォントの x ハイト（`ex` の長さ）。
    latin_ex: Sp,
    entries: &'a [Entry<'a>],
    notes: &'a crate::notes::Prepared<'a>,
    /// 組んだ表（[`Sequence::tables`] と同じ並び）。
    tables: &'a [table::TableLayout<'a>],
}

impl Cx<'_> {
    /// 長さを本文の字の大きさで解決する。
    fn resolve(&self, l: Length) -> Sp {
        para::resolve_length(l, self.s.ja_font_size(), self.s.font_size, self.latin_ex)
    }

    /// ブロックの外部オブジェクトの行取り（キャプションを除く）。
    fn object_cell(&self, lines: crate::BlockLines) -> Sp {
        let g = self.geometry;
        match lines {
            crate::BlockLines::Lines(n) => g.block_extent(n.max(1) as usize),
            crate::BlockLines::Length(l) => g.block_extent(g.lines_for(self.resolve(l))),
        }
    }

    /// 本文の一行の要素（ほかの要素はこれを変えて作る）。
    fn body(&self) -> Piece {
        Piece {
            extent: self.geometry.block_extent(1),
            gap: self.geometry.leading(),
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
            head: Sp::ZERO,
            head_verso: false,
            split_top: Sp::ZERO,
            frame_inset: Sp::ZERO,
        }
    }

    /// 種類 `k` の注の字の大きさと行間。
    fn note_metrics(&self, k: NoteKind) -> (Sp, Sp) {
        let s = self.s;
        let style = s.notes.style(k);
        let scale = if style.size.0 > 0 { style.size } else { Scaled::ONE };
        let size = s.ja_font_size().scale(scale);
        let leading = match style.leading {
            Some(l) => para::resolve_length(l, size, s.font_size.scale(scale), self.latin_ex.scale(scale)),
            None => self.geometry.leading().scale(scale),
        };
        (size, leading)
    }

    /// 段落 `i` の行を確定する（段落の問題・行に掛かる字・行あふれの診断を足す）。文書全体最適化で決めた行
    /// （`overrides`）は、行ごとの行長と行頭の下げで組む（回り込む浮動体の横の行）。
    fn set_lines(&self, i: usize, overrides: &Overrides, diagnostics: &mut Vec<Diagnostic>) -> Vec<SetLine> {
        let (s, geometry) = (self.s, self.geometry);
        let e = &self.entries[i];
        let (para, p) = (e.para, e.source.paragraph);
        for (inline, msg) in &para.problems {
            let kind = match msg {
                crate::Message::MissingGlyph { .. }
                | crate::Message::FormulaProblem(crate::FormulaProblem::MissingGlyph(_)) => {
                    DiagnosticKind::MissingGlyph
                }
                _ => DiagnosticKind::Input,
            };
            diagnostics.push(Diagnostic { kind, source: p.inlines[*inline as usize].source, message: msg.clone() });
        }
        let set_lines = match overrides.get(&i) {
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
            None => line::set_lines(para, e.breaks, e.measure),
        };
        // 大きさ・位置を変えた字が、隣の行の字の枠に掛かるか。
        let reach = geometry.block_extent(2) - geometry.ja_size() - s.ja_font_size().half();
        for &(inline, before, after) in &para.extents {
            if before.max(after) <= reach {
                continue;
            }
            // 式を含む行が行取りの中央にあれば、増えた分の半分ずつを両側に使える。
            let extra = if e.source.doc_para.is_some()
                && matches!(e.source.kind, Kind::Body | Kind::Quote(_))
                && matches!(p.inlines[inline as usize].kind, InlineKind::Formula(_))
                && let Some((j, set)) = set_lines
                    .iter()
                    .enumerate()
                    .find(|(_, set)| para.units[set.start..=set.last].iter().any(|u| u.inline == inline))
                && j >= para.run_around.map_or(0, |(n, _)| n)
                && let (n, true) = flow::line_lines(para, p, set, geometry)
            {
                (geometry.block_extent(n as usize) - geometry.ja_size()).half()
            } else {
                Sp::ZERO
            };
            if before.max(after) > reach + extra {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::Input,
                    source: p.inlines[inline as usize].source,
                    message: crate::Message::RaisedOverlapsLine,
                });
            }
        }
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
    }
}

/// 中間表現を決める設定の鍵。
fn context_key(s: &Settings, formulas: Option<&dyn crate::Formulas>) -> u128 {
    let mut h = Xxh3::new();
    s.direction.hash(&mut h);
    s.fonts.math.as_ref().map(crate::FontData::id).hash(&mut h);
    formulas.map(crate::Formulas::revision).hash(&mut h);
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
    cell: Option<(Direction, Option<crate::Align>)>,
) -> u128 {
    let mut h = Xxh3::new();
    ctx.hash(&mut h);
    cell.hash(&mut h);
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
