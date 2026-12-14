//! 組版の全体を通す試験。和文のフォントは `WARITSUKE_TEST_JA_FONT`（既定は TeX Live の原ノ味明朝）、
//! 欧文のフォントは `WARITSUKE_TEST_LATIN_FONT`（既定は TeX Live の TeX Gyre Termes）。なければ飛ばす。

use crate::doc::{
    Block, Document, Inline, InlineKind, Paragraph, Ruby, RubyKind, RubyPair, RubyPosition, ScriptColumn, ScriptedBase,
    SourceSpan,
};
use crate::engine::{Engine, Mode};
use crate::font::FontData;
use crate::jlreq::{self, Class, KinsokuLevel};
use crate::length::{Length, Scaled, Sp};
use crate::line::{self, Method};
use crate::para::{self, Ctx, Para};
use crate::settings::{Direction, FontRule, FontSet, LineSpacing, PageMode, PageSpec, Rules, Settings};
use crate::shape::{Face, FaceSel, Fonts};

fn font(var: &str, default: &str) -> Option<FontData> {
    let path = std::env::var(var).unwrap_or_else(|_| default.into());
    std::fs::read(path).ok().map(FontData::new)
}

fn fonts() -> Option<FontSet> {
    let tl = "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public";
    Some(FontSet::new(
        font("WARITSUKE_TEST_JA_FONT", &format!("{tl}/haranoaji/HaranoAjiMincho-Regular.otf"))?,
        font("WARITSUKE_TEST_LATIN_FONT", &format!("{tl}/tex-gyre/texgyretermes-regular.otf"))?,
    ))
}

fn settings(fonts: FontSet, direction: Direction, chars: u32) -> Settings {
    Settings {
        direction,
        fonts,
        font_size: Sp(10 * 65536),
        ja_font_scale: Scaled::ONE,
        page: PageSpec {
            mode: PageMode::Unpaged,
            chars_per_line: chars,
            line_spacing: LineSpacing::Pitch(Length::Zw(Scaled(65536 * 7 / 4))),
            color: None,
        },
        rules: Rules::default(),
        focus_breaking: Default::default(),
        notes: crate::NoteSettings::for_direction(direction),
    }
}

fn text(s: &str) -> Inline {
    Inline { kind: InlineKind::Text(s.into()), source: SourceSpan::default(), style: Default::default() }
}

fn para_of(inlines: Vec<Inline>) -> Paragraph {
    Paragraph { inlines, ..Paragraph::default() }
}

/// 試験の段落の中間表現を作る。
fn build(s: &Settings, p: &Paragraph) -> Para {
    build_with_formulas(s, p, None)
}

fn build_with_formulas(s: &Settings, p: &Paragraph, formulas: Option<&dyn crate::Formulas>) -> Para {
    let set = &s.fonts;
    let faces: std::collections::HashMap<_, _> = [&set.ja, &set.latin]
        .into_iter()
        .chain(set.overrides.iter().chain(&set.fallback).map(|r| &r.font))
        .chain(set.faces.iter().map(|f| &f.font))
        .map(|f| (f.id(), Face::load(f).unwrap()))
        .collect();
    let fonts = Fonts::new(set, &faces);
    let cx = Ctx {
        formulas,
        math: s.fonts.math.as_ref(),
        fonts: fonts.view(),
        direction: s.direction,
        ja_size: s.ja_font_size(),
        latin_size: s.font_size,
        rules: s.rules,
        notes: &s.notes,
        numbers: &[],
        heading_punctuation: Default::default(),
        role: crate::TextRole::Plain,
    };
    para::build(p, &cx)
}

const NOVEL: &str = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で\
ニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生と\
いう人間中で一番獰悪な種族であったそうだ。「この書生というのは時々我々を捕えて煮て食う」という話である。しかし\
その当時は何という考もなかったから別段恐しいとも思わなかった。ただ彼の掌に載せられてスーと持ち上げられた時、\
何だかフワフワした感じがあったばかりである。";

/// 和文だけの段落では、箱と字が一対一に対応する。各行の先頭と末尾の字が禁則を守り、行の幅が行長に一致する。
#[test]
fn kinsoku_and_justification() {
    let Some(f) = fonts() else { return };
    for direction in [Direction::Yoko, Direction::Tate] {
        for chars in [10, 13, 17, 23] {
            let s = settings(f.clone(), direction, chars);
            let p = para_of(vec![text(NOVEL)]);
            let para = build(&s, &p);
            let cs: Vec<char> = NOVEL.chars().collect();
            assert_eq!(para.units.len(), cs.len());
            let measure = Sp(s.ja_font_size().0 * i64::from(chars));
            for method in [Method::Greedy, Method::Optimal] {
                let ends = line::break_lines(&para, measure, method);
                let mut start = 0;
                for (k, &last) in ends.iter().enumerate() {
                    let head = jlreq::relax(cs[start], jlreq::classify(cs[start]), KinsokuLevel::Level3);
                    let tail = jlreq::relax(cs[last], jlreq::classify(cs[last]), KinsokuLevel::Level3);
                    assert!(
                        jlreq::spacing(jlreq::Side::Head, jlreq::Side::Char(head), jlreq::Reduction::Jlreq).is_some()
                            || start == 0,
                        "{method:?} {chars} 行 {k} の行頭：{}",
                        cs[start]
                    );
                    assert!(tail != Class::OPENING, "{method:?} {chars} 行 {k} の行末：{}", cs[last]);
                    let set = line::set_line(&para, start, last, measure);
                    assert_eq!(set.overflow, Sp::ZERO, "{method:?} {chars} 行 {k} がはみ出した");
                    if last + 1 < cs.len() {
                        // 行の幅（最後の箱の終わり＋末尾の空き）が行長に一致する。
                        let end_gap = para.glue(para.seams[last].end).natural;
                        let shrink: Sp = para.glue(para.seams[last].end).shrink.iter().copied().sum();
                        let w = *set.positions.last().unwrap() + para.units[last].width;
                        assert!(
                            w + end_gap == measure || w + end_gap - shrink == measure,
                            "{method:?} {chars} 行 {k}：{} ≠ {}",
                            (w + end_gap).0,
                            measure.0
                        );
                    }
                    start = last + 1;
                }
                assert_eq!(start, cs.len());
            }
        }
    }
}

/// 約物は半角の箱になる。
#[test]
fn half_width_punctuation() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let para = build(&s, &para_of(vec![text("あ、「い」。")]));
    let em = s.ja_font_size();
    let widths: Vec<Sp> = para.units.iter().map(|u| u.width).collect();
    assert_eq!(widths, vec![em, Sp(em.0 / 2), Sp(em.0 / 2), em, Sp(em.0 / 2), Sp(em.0 / 2)]);
    // 読点の後ろの二分、始め括弧の前の二分は重ねない（附属書 B 表1：読点→始め括弧は二分）。
    let mid = |k: usize| para.glue(para.seams[k].mid).natural;
    assert_eq!(mid(1), Sp(em.0 / 2));
    // 終わり括弧と句点の間はベタ。
    assert_eq!(mid(4), Sp::ZERO);
}

/// グループルビ：ルビが短いときは 1:2:1、長いときは親文字を 1:2:1 で空ける。
#[test]
fn group_ruby_distribution() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let ruby = |base: &str, r: &str| Inline {
        kind: InlineKind::Ruby(Ruby::new(RubyKind::Group { base: base.into(), ruby: r.into() })),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    // 親文字三字（3 em）にルビ二字（1 em）：余り 2 em を 1:2:1 → 前後 0.5 em、間 1 em。
    let para = build(&s, &para_of(vec![ruby("山茶花", "かな")]));
    assert_eq!(para.units.len(), 1);
    assert_eq!(para.units[0].width, Sp(em.0 * 3));
    let rx: Vec<Sp> = para.glyphs.iter().filter(|g| g.size < em).map(|g| g.inline).collect();
    assert_eq!(rx, vec![Sp(em.0 / 2), Sp(em.0 / 2 + em.0 / 2 + em.0)]);
    // 親文字一字（1 em）にルビ四字（2 em）：箱は 2 em、親文字は中央。
    let para = build(&s, &para_of(vec![ruby("峻", "しゅんけ")]));
    assert_eq!(para.units[0].width, Sp(em.0 * 2));
    let bx: Vec<Sp> = para.glyphs.iter().filter(|g| g.size == em).map(|g| g.inline).collect();
    assert_eq!(bx, vec![Sp(em.0 / 2)]);
}

/// モノルビの掛け：ルビが長ければ、隣の平仮名に掛かる分だけ字間が詰まる。漢字には掛けない。
#[test]
fn mono_ruby_overhang() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let mono = |b: &str, r: &str| Inline {
        kind: InlineKind::Ruby(Ruby::new(RubyKind::Mono(vec![RubyPair { base: b.into(), ruby: r.into() }]))),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    // 「頁」に三字のルビ（1.5 em）：はみ出し 0.25 em ずつ。前の平仮名、後ろの漢字。
    let para = build(&s, &para_of(vec![text("の"), mono("頁", "ぺえじ"), text("数")]));
    assert_eq!(para.units[1].width, Sp(em.0 * 3 / 2));
    assert_eq!(para.seams[0].mid.kern, Sp(-em.0 / 4)); // 平仮名に掛ける
    assert_eq!(para.seams[1].mid.kern, Sp::ZERO); // 漢字には掛けない
}

/// 段落最適化の結果は、改行の位置の全ての組み合わせの中で費用が最小（小さな段落で全数探索と比べる）。
/// 行の悪さの単調性：同じ行頭から、改行の位置を後ろにして行を延ばすと、空ける行の悪さは増えず、詰める行の
/// 悪さは減らない。欧文間隔（第 1 段階）・和欧間（第 2 段階）・行頭行末の字間の差し替え・ぶら下げ・割注・
/// ルビを含む段落で、収まる行の全ての組を確かめる。
#[test]
fn badness_is_monotone_in_line_length() {
    let Some(f) = fonts() else { return };
    let samples: Vec<Vec<Inline>> = vec![
        vec![text("吾輩は猫である。名前はまだ無い。「どこで生れたか」とんと見当がつかぬ。")],
        vec![text(
            "和文の後ろに the quick brown fox jumps over the lazy dog と続け、また和文、そして English words again です。",
        )],
        vec![
            text("これは"),
            inline(InlineKind::Warichu("割注の中身がここに入ります".into())),
            text("という文で、Latin text と和文、"),
            inline(InlineKind::Ruby(Ruby::new(RubyKind::Group {
                base: "東京".into(), ruby: "とうきょう".into()
            }))),
            text("の話を続ける。"),
        ],
        vec![text("a b c d e f g h i j k l m n o p q r s t u v w x y z、あいうえお、かきくけこ。")],
    ];
    for direction in [Direction::Yoko, Direction::Tate] {
        for hanging in [false, true] {
            for chars in [7, 11, 16] {
                let mut s = settings(f.clone(), direction, chars);
                s.rules.hanging = hanging;
                let measure = Sp(s.ja_font_size().0 * chars as i64);
                for inlines in &samples {
                    let para = build(&s, &para_of(inlines.clone()));
                    let n = para.units.len();
                    for start in 0..n {
                        let lines: Vec<(usize, u64, Sp)> = (start..n)
                            .filter_map(|last| {
                                line::single_line_badness(&para, measure, start, last).map(|(b, need)| (last, b, need))
                            })
                            .collect();
                        for w in lines.windows(2) {
                            let ((l0, b0, n0), (l1, b1, n1)) = (w[0], w[1]);
                            let ctx = format!("{direction:?} hanging={hanging} chars={chars} {start}..={l0} / ..={l1}");
                            if n0 > Sp::ZERO && n1 > Sp::ZERO {
                                assert!(b1 <= b0, "空ける行の悪さが増えた：{b0} → {b1}（{ctx}）");
                            }
                            if n0 < Sp::ZERO && n1 < Sp::ZERO {
                                assert!(b1 >= b0, "詰める行の悪さが減った：{b0} → {b1}（{ctx}）");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn optimal_matches_brute_force() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 7);
    let sample = "吾輩は猫である。名前はまだ無い。「どこで生れたか」とんと見当がつかぬ。";
    let para = build(&s, &para_of(vec![text(sample)]));
    let measure = Sp(s.ja_font_size().0 * 7);
    let ends = line::break_lines(&para, measure, Method::Optimal);
    let n = para.units.len();
    // 行の費用の表（収まる行だけ）。
    type Cost = Option<(u64, u8, bool)>;
    let cost: Vec<Vec<Cost>> = (0..n)
        .map(|i| (0..n).map(|j| if j < i { None } else { line::single_line_cost(&para, measure, i, j) }).collect())
        .collect();
    let mut start = 0;
    let mut best = 0;
    let mut prev = (2, false);
    for &last in &ends {
        let (d, f, h) = cost[start][last].expect("段落最適化の行は収まる");
        best += d + line::transition_demerits(prev, (f, h), last + 1 == n);
        prev = (f, h);
        start = last + 1;
    }
    // 全数探索：前の行の状態と箱 i からの残りの、改行の位置の全ての組み合わせの費用の最小（メモ化）。
    fn search(
        cost: &[Vec<Cost>],
        start: usize,
        prev: (u8, bool),
        memo: &mut std::collections::HashMap<(usize, (u8, bool)), Option<u64>>,
    ) -> Option<u64> {
        let n = cost.len();
        if start == n {
            return Some(0);
        }
        if let Some(v) = memo.get(&(start, prev)) {
            return *v;
        }
        let v = (start..n)
            .filter_map(|last| {
                let (d, f, h) = cost[start][last]?;
                let t = line::transition_demerits(prev, (f, h), last + 1 == n);
                Some(d + t + search(cost, last + 1, (f, h), memo)?)
            })
            .min();
        memo.insert((start, prev), v);
        v
    }
    let mut memo = std::collections::HashMap::new();
    assert_eq!(Some(best), search(&cost, 0, (2, false), &mut memo));
}

/// 差分組版：同じエンジンで編集を重ねて組んだ結果と、毎回新しいエンジンで組んだ結果が等しい。
#[test]
fn incremental_equals_full() {
    let Some(f) = fonts() else { return };
    let mut rng = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move |m: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % m
    };
    let pieces = ["吾輩は猫である。", "名前は", "まだ無い", "「どこで」", "、", "Web ", "2026年", "とんと"];
    let make_inline = |k: u64, start: u32| {
        let source = SourceSpan { start, end: start + 1 };
        match k {
            0 => Inline {
                kind: InlineKind::Ruby(Ruby::new(RubyKind::Group {
                    base: "山茶花".into(), ruby: "さざんか".into()
                })),
                source,
                style: Default::default(),
            },
            1 => Inline {
                kind: InlineKind::Ruby(Ruby::new(RubyKind::Mono(vec![
                    RubyPair { base: "親".into(), ruby: "おや".into() },
                    RubyPair { base: "子".into(), ruby: "こ".into() },
                ]))),
                source,
                style: Default::default(),
            },
            2 => Inline { kind: InlineKind::Kern(Length::Zw(Scaled(16384))), source, style: Default::default() },
            3 => Inline {
                kind: InlineKind::TateChuYoko(vec![crate::doc::TcyPart::Text("12".into())]),
                source,
                style: Default::default(),
            },
            4 => Inline { kind: InlineKind::LineBreak, source, style: Default::default() },
            k => Inline {
                kind: InlineKind::Text(pieces[(k as usize) % pieces.len()].into()),
                source,
                style: Default::default(),
            },
        }
    };
    for direction in [Direction::Tate, Direction::Yoko] {
        let mut doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 12),
            blocks: vec![],
            script_lang: None,
            spans: Vec::new(),
        };
        let mut engine = Engine::new();
        for step in 0..40 {
            // 編集：段落を足す・消す・段落の中に要素を足す。原稿の範囲もずらす。
            match next(3) {
                0 => {
                    let n = 1 + next(6);
                    let inlines = (0..n).map(|_| make_inline(next(13), step)).collect();
                    let at = next(doc.blocks.len() as u64 + 1) as usize;
                    doc.blocks.insert(at, Block::Paragraph(Paragraph { inlines, ..Paragraph::default() }));
                }
                1 if !doc.blocks.is_empty() => {
                    let at = next(doc.blocks.len() as u64) as usize;
                    doc.blocks.remove(at);
                }
                _ if !doc.blocks.is_empty() => {
                    let at = next(doc.blocks.len() as u64) as usize;
                    let Block::Paragraph(p) = &mut doc.blocks[at] else { continue };
                    let pos = next(p.inlines.len() as u64 + 1) as usize;
                    p.inlines.insert(pos, make_inline(next(13), step));
                }
                _ => {}
            }
            let focus = (!doc.blocks.is_empty()).then(|| next(doc.blocks.len() as u64) as usize);
            let mode = Mode::Preview { focus };
            let incremental = engine.layout(&doc, mode);
            let full = Engine::new().layout(&doc, mode);
            assert_eq!(incremental, full, "{direction:?} の {step} 回目の編集の後");
        }
    }
}

/// 縦中横：縦組では一字分の箱に、回転しない字形を横に並べ、中央を行の中心線に合わせる。
#[test]
fn tatechuyoko_box() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Tate, 20);
    let em = s.ja_font_size();
    let tcy = Inline {
        kind: InlineKind::TateChuYoko(vec![crate::doc::TcyPart::Text("12".into())]),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let para = build(&s, &para_of(vec![text("第"), tcy, text("回")]));
    assert_eq!(para.units.len(), 3);
    assert_eq!(para.units[1].width, em);
    let g: Vec<_> = para.glyphs[para.units[1].glyphs.start as usize..para.units[1].glyphs.end as usize].to_vec();
    assert_eq!(g.len(), 2);
    assert!(g.iter().all(|g| !g.rotated));
    // 二字の左端と右端が、中心線に対して対称（字の送り幅の合計の半分だけ左から始まる）。
    let width = g[1].block - g[0].block;
    assert_eq!(g[0].block, -width);
    // 縦中横の前後は漢字とベタ。
    assert_eq!(para.glue(para.seams[0].mid).natural, Sp::ZERO);
}

/// ぶら下げ：行頭に来る句点を、前の行の末尾の版面の外に出す。使わなければ追い出しになる。
#[test]
fn hanging_punctuation() {
    let Some(f) = fonts() else { return };
    let sample = "あいうえお。かきくけこ";
    for hanging in [false, true] {
        let mut s = settings(f.clone(), Direction::Yoko, 5);
        s.rules.hanging = hanging;
        s.rules.indent = Length::Abs(Sp::ZERO);
        let para = build(&s, &para_of(vec![text(sample)]));
        let measure = Sp(s.ja_font_size().0 * 5);
        for method in [Method::Greedy, Method::Optimal] {
            let ends = line::break_lines(&para, measure, method);
            if hanging {
                assert_eq!(ends[0], 5, "{method:?}：句点まで一行目");
                let set = line::set_line(&para, 0, 5, measure);
                assert_eq!(set.overflow, Sp::ZERO);
                assert_eq!(set.positions[5], measure, "句点は版面の外");
            } else {
                assert_eq!(ends[0], 3, "{method:?}：「お」を追い出す");
            }
        }
    }
}

/// 割注：字は本文の半分の大きさで、箱の幅は字の半分。行をまたいで分けられ、行ごとに二行に組む。
#[test]
fn warichu_two_rows() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 6);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    let wari = Inline {
        kind: InlineKind::Warichu("ここは割注の中身ですがとても長い説明が続きます".into()),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let doc = Document {
        counters: vec![],
        settings: s.clone(),
        blocks: vec![Block::Paragraph(para_of(vec![text("本文"), wari, text("続き")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let para = build(
        &s,
        &doc.blocks
            .iter()
            .find_map(|b| match b {
                Block::Paragraph(p) => Some(p.clone()),
                _ => None,
            })
            .unwrap(),
    );
    // 本文二字＋割注二十三字＋本文二字。割注の箱は字の半分（本文の 1/4）。
    assert_eq!(para.units.len(), 27);
    assert!(para.units[2..25].iter().all(|u| u.width == Sp(em.0 / 4) && u.warichu.is_some()));
    // 割注の中で改行できる。
    let measure = Sp(em.0 * 6);
    let ends = line::break_lines(&para, measure, Method::Greedy);
    assert!(ends.len() >= 2 && (2..24).contains(&ends[0]), "{ends:?}");
    // 組んだ結果で、一行目の割注の字は二行（上下）に分かれる。
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let small: Vec<Sp> = layout.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) if r.size < em => Some(r.glyphs.iter().map(|g| g.y)),
            _ => None,
        })
        .flatten()
        .collect();
    let mut rows: Vec<Sp> = small.clone();
    rows.sort();
    rows.dedup();
    assert!(rows.len() >= 2, "割注の字が二つの高さに分かれる：{rows:?}");
}

/// 行末の中点類：前後の四分を一緒にベタにしてよい（JLReq の方法の第 3 段階）。
#[test]
fn line_end_middle_dot() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 4);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    // 「あいう・」は自然な幅で 3 em ＋ 四分 ＋ 半角 ＋ 四分 ＝ 4 em。両方の四分を詰めれば 3.5 em に収まる。
    let para = build(&s, &para_of(vec![text("あいう・えお")]));
    let measure = Sp(em.0 * 7 / 2);
    let set = line::set_line(&para, 0, 3, measure);
    assert_eq!(set.overflow, Sp::ZERO);
    assert_eq!(set.positions[3], Sp(em.0 * 3), "中点の前の四分がベタになる");
}

/// 演算記号の前の四分（「これは−5」）と、等号類と欧文・数字の間のベタ（JLReq §3.7.4）。
#[test]
fn math_operator_spacing() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let para = build(&s, &para_of(vec![text("は−5＝a")]));
    let mid = |k: usize| para.glue(para.seams[k].mid).natural;
    assert_eq!(mid(0), Sp(em.0 / 4)); // 「は」と「−」の間は四分
    assert_eq!(mid(1), Sp::ZERO); // 「−」と「5」はベタ
    assert_eq!(mid(2), Sp::ZERO); // 「5」と「＝」
}

/// `ex` は欧文のフォントの x の高さ。
#[test]
fn ex_is_x_height() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let latin = Face::load(&s.fonts.latin).unwrap();
    let ex = para::resolve_length(
        Length::Ex(Scaled::ONE),
        s.ja_font_size(),
        s.font_size,
        latin.to_sp(latin.x_height(), s.font_size),
    );
    assert!(ex > Sp(s.font_size.0 * 4 / 10) && ex < Sp(s.font_size.0 * 5 / 10), "{ex:?}");
}

fn mono_ruby(b: &str, r: &str, position: Option<RubyPosition>) -> Inline {
    let kind = RubyKind::Mono(vec![RubyPair { base: b.into(), ruby: r.into() }]);
    Inline { kind: InlineKind::Ruby(Ruby { kind, position }), source: SourceSpan::default(), style: Default::default() }
}

fn jukugo(pairs: &[(&str, &str)]) -> Inline {
    let pairs = pairs.iter().map(|(b, r)| RubyPair { base: (*b).into(), ruby: (*r).into() }).collect();
    Inline {
        kind: InlineKind::Ruby(Ruby::new(RubyKind::Jukugo(pairs))),
        source: SourceSpan::default(),
        style: Default::default(),
    }
}

/// 平仮名一字を挟む二つのルビ：前のルビは平仮名にルビ一字分まで掛け、後ろのルビは、平仮名に前から掛かった
/// 量を引いた分までしか掛けない（JLReq §3.3.8 の注。二つのルビの間をルビ一字分空ける）。
#[test]
fn ruby_sandwich() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    // 「漢」「字」に四字のルビ（2 em）：はみ出し 0.5 em ずつ（ルビ一字分）。
    let para =
        build(&s, &para_of(vec![mono_ruby("漢", "かかかか", None), text("の"), mono_ruby("字", "じじじじ", None)]));
    assert_eq!(para.seams[0].mid.kern, Sp(-em.0 / 2));
    assert_eq!(para.seams[1].mid.kern, Sp::ZERO);
    // 掛かりが半分（0.25 em）なら、後ろのルビは残りの 0.25 em まで掛けられる。
    let para = build(&s, &para_of(vec![mono_ruby("漢", "かかか", None), text("の"), mono_ruby("字", "じじじ", None)]));
    assert_eq!(para.seams[0].mid.kern, Sp(-em.0 / 4));
    assert_eq!(para.seams[1].mid.kern, Sp(-em.0 / 4));
}

/// 終わり括弧の後ろの二分にルビを掛けたら、その二分は詰めても 0 未満にならない（JLReq §3.3.8：詰めたら、
/// 掛けの量も詰めた後の空きまで）。中点類は、四分の空きに掛けた残りを字面に掛ける。
#[test]
fn ruby_overhang_onto_punctuation_space() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let para = build(&s, &para_of(vec![text("」"), mono_ruby("頁", "ぺえじ", None)]));
    let mid = para.seams[0].mid;
    let g = para.glue(mid);
    // 0.25 em のはみ出しは二分の空きに収まる。空きの残りは 0.25 em で、それより詰めない。
    assert_eq!((mid.kern, g.natural), (Sp::ZERO, Sp(em.0 / 4)));
    assert!(g.shrink.iter().copied().sum::<Sp>() <= g.natural);
    assert!(g.shrink.iter().copied().sum::<Sp>() > Sp::ZERO);
    // 中点の前の四分（0.25 em）に掛け、残りの 0.25 em を中点の字面に掛ける。
    let para = build(&s, &para_of(vec![mono_ruby("頁", "ぺえじじ", None), text("・")]));
    let mid = para.seams[0].mid;
    assert_eq!((mid.kern, para.glue(mid).natural), (Sp(-em.0 / 4), Sp::ZERO));
}

/// 肩付き（縦組）：一字のルビは親文字の先頭に揃え、長いルビは後ろに優先してはみ出す。横組では中付き。
#[test]
fn katatsuki() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Tate, 20);
    let em = s.ja_font_size();
    let ruby_pens =
        |para: &Para| -> Vec<Sp> { para.glyphs.iter().filter(|g| g.size < em).map(|g| g.inline).collect::<Vec<_>>() };
    let base_pen = |para: &Para| para.glyphs.iter().find(|g| g.size == em).map(|g| g.inline).unwrap();
    let kata = Some(RubyPosition::Kata);
    let one = |s: &Settings, pos| build(s, &para_of(vec![mono_ruby("目", "め", pos)]));
    let naka = one(&s, None);
    let k = one(&s, kata);
    // 縦組の正立の字形の位置は字形ごとのずれを含むので、中付きとの差で比べる（ルビ一字は 0.5 em の箱の半分）。
    assert_eq!(ruby_pens(&naka)[0] - ruby_pens(&k)[0], Sp(em.0 / 4));
    // 文書の既定を肩付きにすると、指定のないルビも肩付き。
    s.rules.ruby.position = RubyPosition::Kata;
    assert_eq!(ruby_pens(&one(&s, None)), ruby_pens(&k));
    // 三字のルビ、後ろが平仮名・前が漢字：後ろにだけ 0.5 em はみ出す（中付きなら前後に 0.25 em）。
    let p = build(&s, &para_of(vec![text("字"), mono_ruby("頁", "ぺえじ", None), text("の")]));
    assert_eq!((p.seams[0].mid.kern, p.seams[1].mid.kern), (Sp::ZERO, Sp(-em.0 / 2)));
    // 横組では肩付きにしない。
    let mut y = s.clone();
    y.direction = Direction::Yoko;
    let p = build(&y, &para_of(vec![mono_ruby("目", "め", kata)]));
    assert_eq!(base_pen(&p) + Sp(em.0 / 4), ruby_pens(&p)[0]);
}

/// 片仮名に掛けるかどうか（O-5）。
#[test]
fn ruby_onto_katakana() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let p = || para_of(vec![text("カ"), mono_ruby("頁", "ぺえじ", None), text("ァ")]);
    let para = build(&s, &p());
    assert_eq!((para.seams[0].mid.kern, para.seams[1].mid.kern), (Sp(-em.0 / 4), Sp(-em.0 / 4)));
    s.rules.ruby.overhang_katakana = false;
    let para = build(&s, &p());
    assert_eq!((para.seams[0].mid.kern, para.seams[1].mid.kern), (Sp::ZERO, Sp::ZERO));
}

/// 熟語ルビ（ルビの長い字がある）は熟語の中で改行でき、分けた部分をそれぞれ組み直す（JLReq §3.3.7）。
#[test]
fn jukugo_split() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    // 居候（い・そうろう）：全体はグループルビと同じ（ルビ 2.5 em、親文字を 1:2:1 で空ける）。
    let para = build(&s, &para_of(vec![jukugo(&[("居", "い"), ("候", "そうろう")])]));
    assert_eq!(para.units.len(), 2);
    assert!(para.seams[0].breakable);
    let total: Sp = para.units.iter().map(|u| u.width).sum();
    assert_eq!(total, Sp(em.0 * 5 / 2));
    // 「居」の後ろで改行：前の行は「居（い）」の一字、後ろの行は「候（そうろう）」のモノルビ（2 em）。
    let measure = Sp(em.0 * 2);
    let first = line::set_line(&para, 0, 0, measure);
    let second = line::set_line(&para, 1, 1, measure);
    assert_eq!(first.overflow, Sp::ZERO);
    assert_eq!(para.units[0].width + para.seams[0].end.kern, em);
    assert_eq!(para.units[1].width + para.seams[0].head.kern, Sp(em.0 * 2));
    // 組み直した字形の位置：前の行の「い」は「居」の中央、後ろの行の「候」は 2 em の中央、ルビは行頭から。
    let place = |set: &line::SetLine| -> Vec<(u32, Sp)> {
        let shifts: std::collections::HashMap<u32, Sp> =
            para::split_shifts(&para, set.start..=set.last, &set.positions).into_iter().collect();
        (set.start..=set.last)
            .flat_map(|u| para.units[u].glyphs.clone().map(move |g| (u, g)))
            .map(|(u, g)| {
                let pos = set.positions[u - set.start];
                (g, pos + para.glyphs[g as usize].inline + shifts.get(&g).copied().unwrap_or_default())
            })
            .collect()
    };
    let a = place(&first);
    assert_eq!(a.iter().map(|x| x.1).collect::<Vec<_>>(), vec![Sp::ZERO, Sp(em.0 / 4)]);
    let b = place(&second);
    let pens: Vec<Sp> = b.iter().map(|x| x.1).collect();
    assert_eq!(pens[0], Sp(em.0 / 2));
    assert_eq!(pens[1..], [Sp(0), Sp(em.0 / 2), Sp(em.0), Sp(em.0 * 3 / 2)]);
}

fn tcy_of(parts: Vec<crate::doc::TcyPart>) -> Inline {
    Inline { kind: InlineKind::TateChuYoko(parts), source: SourceSpan::default(), style: Default::default() }
}

/// 縦中横の中身が一字分より広いとき：縮める設定なら一字分に収め、縮めない設定なら箱は一字分のまま中身が
/// はみ出す。
#[test]
fn tatechuyoko_fit() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Tate, 20);
    let em = s.ja_font_size();
    let t = || para_of(vec![tcy_of(vec![crate::doc::TcyPart::Text("2026".into())])]);
    let extent = |p: &Para| {
        let g = &p.glyphs;
        let last = g.last().unwrap();
        // 最後の字形の送り幅は、最初の字形との距離から推す（字形はすべて同じ数字の幅）。
        let step = (last.block - g[0].block).0 / (g.len() as i64 - 1);
        (g[0].block, Sp(last.block.0 + step))
    };
    let p = build(&s, &t());
    assert_eq!(p.units[0].width, em);
    assert!(p.glyphs.iter().all(|g| g.x_scale < Scaled::ONE));
    let (a, b) = extent(&p);
    assert!((b - a - em).0.abs() <= 4 && (a + b).0.abs() <= 4, "{a:?} {b:?}");
    s.rules.tatechuyoko = crate::settings::TcyFit::Overflow;
    let p = build(&s, &t());
    assert_eq!(p.units[0].width, em);
    assert!(p.glyphs.iter().all(|g| g.x_scale == Scaled::ONE));
    let (a, b) = extent(&p);
    assert!(b - a > em);
}

/// 縦中横の一部に付くルビは、その部分の上に横書きで、部分の中央に揃える。箱はルビの字の大きさだけ延びる。
#[test]
fn tatechuyoko_partial_ruby() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Tate, 20);
    let em = s.ja_font_size();
    let ruby = Ruby::new(RubyKind::Group { base: "2".into(), ruby: "に".into() });
    let parts = vec![crate::doc::TcyPart::Text("1".into()), crate::doc::TcyPart::Ruby(ruby)];
    let p = build(&s, &para_of(vec![tcy_of(parts)]));
    assert_eq!(p.units[0].width, em + Sp(em.0 / 2));
    let base: Vec<_> = p.glyphs.iter().filter(|g| g.size != Sp(em.0 / 2)).collect();
    let r = p.glyphs.iter().find(|g| g.size == Sp(em.0 / 2)).unwrap();
    // ルビは「2」の上：「2」の幅の中央に、ルビの字の中央が来る。
    let two = (base[1].block, -base[0].block); // 「2」の範囲（中身は中心線に対して対称）
    assert_eq!(r.block + Sp(em.0 / 4), Sp((two.0 + two.1).0 / 2));
    assert!(r.inline < base[0].inline);
}

fn warichu_of(s: &str) -> Inline {
    Inline { kind: InlineKind::Warichu(s.into()), source: SourceSpan::default(), style: Default::default() }
}

/// 割注の前後の括弧は割注始め・終わり括弧類（cl-28・cl-29）：全角の箱で、前・後ろの漢字・仮名とベタ。
#[test]
fn warichu_brackets() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let para = build(&s, &para_of(vec![text("本（"), warichu_of("割注"), text("）文")]));
    assert_eq!(para.units[1].width, em);
    assert_eq!(para.units[4].width, em);
    assert_eq!(para.glue(para.seams[0].mid).natural, Sp::ZERO);
    assert_eq!(para.glue(para.seams[4].mid).natural, Sp::ZERO);
    // 割注始め括弧の後ろ・割注終わり括弧の前では改行しない。
    assert!(!para.seams[1].breakable && !para.seams[3].breakable);
    // 割注でない括弧は、今までどおり半角の箱。
    let para = build(&s, &para_of(vec![text("本（文）")]));
    assert_eq!(para.units[1].width, Sp(em.0 / 2));
}

/// 割注の二行（JLReq §3.4.2）：分けてよい位置のうち、二行目が一行目より長くならない、半分に最も近い所で
/// 分ける。字の数が奇数なら一行目が一字多く、割注の幅は一行目の長さ（二行目は短いまま）。
#[test]
fn warichu_rows() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    let w = Sp(em.0 / 2); // 割注の字の大きさ
    // 五字：一行目三字、二行目二字。割注の幅は三字分。
    let para = build(&s, &para_of(vec![warichu_of("あいうえお"), text("本")]));
    let g = &para.warichu[0];
    assert_eq!(g.rows(0, 5), (3, Sp(w.0 * 3), Sp(w.0 * 2)));
    let set = line::set_line(&para, 0, 5, Sp(em.0 * 20));
    assert_eq!(set.positions[5], Sp(w.0 * 3));
    let shifts: std::collections::HashMap<u32, (Sp, Sp)> =
        para::warichu_layout(&para, 0, 5, &set.positions, Direction::Yoko, em).into_iter().collect();
    let at = |u: usize| {
        let gi = para.units[u].glyphs.start;
        (set.positions[u] + para.glyphs[gi as usize].inline + shifts[&gi].0, shifts[&gi].1)
    };
    // 一行目は上、二行目は下。二行とも割注の始まりから字の大きさの間隔で並ぶ（詰まらない）。
    assert_eq!(at(0), (Sp::ZERO, Sp(-em.0 / 4)));
    assert_eq!(at(2), (Sp(w.0 * 2), Sp(-em.0 / 4)));
    assert_eq!(at(3), (Sp::ZERO, Sp(em.0 / 4)));
    assert_eq!(at(4), (w, Sp(em.0 / 4)));
    // 読点の前では分けない（二行目を読点で始めない）。
    let para = build(&s, &para_of(vec![warichu_of("ああ、いい")]));
    assert_eq!(para.warichu[0].rows(0, 5).0, 3);
}

/// 割注の中の欧文は、欧文のフォントで、割注の大きさ（欧文の字の大きさの半分）で組む。
#[test]
fn warichu_latin() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Tate, 20);
    let para = build(&s, &para_of(vec![warichu_of("和文 and Latin")]));
    let latin: Vec<_> = para.glyphs.iter().filter(|g| g.face == FaceSel::LATIN).collect();
    assert_eq!(latin.len(), "andLatin".len());
    assert!(latin.iter().all(|g| g.size == Sp(s.font_size.0 / 2) && g.rotated));
    // 和文二字＋欧文二語。
    assert_eq!(para.units.len(), 4);
}

fn inline(kind: InlineKind) -> Inline {
    Inline { kind, source: SourceSpan::default(), style: Default::default() }
}

/// 圏点：和文の字ごとに半分の大きさの記号を、横組では上に置く。句読点には付けない。
#[test]
fn emphasis_dots() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let para = build(&s, &para_of(vec![inline(InlineKind::Emphasis { text: "強調、".into(), mark: None })]));
    assert_eq!(para.units.len(), 3);
    let marks = |u: usize| {
        para.glyphs[para.units[u].glyphs.start as usize..para.units[u].glyphs.end as usize]
            .iter()
            .filter(|g| g.size == Sp(em.0 / 2))
            .count()
    };
    assert_eq!((marks(0), marks(1), marks(2)), (1, 1, 0));
    // 記号は親文字の上（行の中心線から、親文字の半分と記号の半分）で、字の箱の中央。
    let g = &para.glyphs[para.units[0].glyphs.start as usize + 1];
    assert!(g.block < Sp(-em.0 / 2));
    // 墨の中心が字の箱の中央に来る（縦組の `﹅` は送り幅の中で墨が片寄るので、墨の枠で揃える）。
    for dir in [Direction::Yoko, Direction::Tate] {
        let s = settings(fonts().unwrap(), dir, 20);
        let para = build(&s, &para_of(vec![inline(InlineKind::Emphasis { text: "強".into(), mark: None })]));
        let g = &para.glyphs[1];
        let face = crate::shape::Face::load(&s.fonts.ja).unwrap();
        let (x, y) = face.ink_center(g.gid).unwrap();
        let (x, y) = (face.to_sp(x, g.size), face.to_sp(y, g.size));
        let ink = if dir == Direction::Tate { g.inline - y } else { g.inline + x };
        assert!((ink.0 - em.0 / 2).abs() <= 1, "{dir:?}: {ink:?}");
    }
}

/// そろえ（JLReq §3.5.3）と字下げ・字上げ（§3.5.2）。
#[test]
fn alignment_and_block_indent() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    let measure = Sp(em.0 * 10);
    let styled = |align| {
        let mut p = para_of(vec![text("見出し")]);
        p.style.align = align;
        build(&s, &p)
    };
    use crate::doc::Align;
    let first = |para: &Para| line::set_line(para, 0, para.units.len() - 1, measure).positions[0];
    assert_eq!(first(&styled(Align::Start)), Sp::ZERO);
    assert_eq!(first(&styled(Align::Center)), Sp(em.0 * 7 / 2));
    assert_eq!(first(&styled(Align::End)), Sp(em.0 * 7));
    // 均等割り：一行でも行長に揃える（最後の字は行末に）。
    let para = styled(Align::Distribute);
    let set = line::set_line(&para, 0, 2, measure);
    assert_eq!(set.positions[2] + para.units[2].width, measure);
    // 字下げ 2 字・字上げ 1 字：行長が 7 字になり、行頭が 2 字下がる。
    let mut p = para_of(vec![text("あいうえおかきくけこ")]);
    p.style.start_indent = Length::Zw(Scaled(2 * 65536));
    p.style.end_indent = Length::Zw(Scaled::ONE);
    let doc = Document {
        counters: vec![],
        settings: s.clone(),
        blocks: vec![Block::Paragraph(p)],
        script_lang: None,
        spans: Vec::new(),
    };
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let xs: Vec<Sp> = layout.pages[0]
        .items
        .iter()
        .flat_map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) => r.glyphs.iter().map(|g| g.x).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect();
    let min = *xs.iter().min().unwrap();
    let max = *xs.iter().max().unwrap();
    assert!(min >= Sp(em.0 * 2) - Sp(em.0 / 4), "{min:?}");
    assert!(max < Sp(em.0 * 9), "{max:?}");
}

/// 字取り（JLReq §3.7.3）：字間を均等に空けて決めた長さにする。中で改行しない。一字なら後ろを空ける。
#[test]
fn jidori() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let j = |t: &str, n: i64| inline(InlineKind::Jidori { text: t.into(), width: Length::Abs(Sp(em.0 * n)) });
    let para = build(&s, &para_of(vec![j("目次", 4)]));
    assert_eq!(para.units.len(), 2);
    assert!(!para.seams[0].breakable);
    assert_eq!(para.units[0].width + para.seams[0].mid.kern + para.units[1].width, Sp(em.0 * 4));
    let para = build(&s, &para_of(vec![j("序", 3), text("本")]));
    assert_eq!(para.units[0].width, Sp(em.0 * 3));
    // 長さより長ければベタ。
    let para = build(&s, &para_of(vec![j("あいうえ", 2)]));
    assert!(para.seams.iter().all(|s| s.mid.kern == Sp::ZERO && !s.breakable));
    // 和字間隔は前だけを空ける：「甲　乙」を 6 字取り → 空きは甲と和字間隔の間に 3 字。
    let para = build(&s, &para_of(vec![j("甲\u{3000}乙", 6)]));
    assert_eq!((para.seams[0].mid.kern, para.seams[1].mid.kern), (Sp(em.0 * 3), Sp::ZERO));
    // 欧文の語の中（ハイフネーションの位置）は空けない。
    let mut s = s;
    s.rules.hyphenate = true;
    let para = build(&s, &para_of(vec![j("typesetting甲", 20)]));
    assert!(para.units.len() > 2, "ハイフネーションの位置で分けてある");
    let n = para.seams.len();
    assert!(para.seams[..n - 1].iter().all(|s| s.mid.kern == Sp::ZERO));
    assert!(para.seams[n - 1].mid.kern > Sp::ZERO);
}

/// 段落末尾処理（JLReq §3.5.4）：最終行が決めた字数に満たない改行を避ける（貪欲法・段落最適化とも）。
#[test]
fn widow() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let measure = Sp(s.ja_font_size().0 * 10);
    let sample = "あいうえおかきくけこさ"; // 11 字：最終行が一字になる
    for method in [Method::Greedy, Method::Optimal] {
        let para = build(&s, &para_of(vec![text(sample)]));
        assert_eq!(line::break_lines(&para, measure, method), vec![9, 10]);
        s.rules.widow = 2;
        let para = build(&s, &para_of(vec![text(sample)]));
        let ends = line::break_lines(&para, measure, method);
        assert_eq!(ends, vec![8, 10], "{method:?}");
        s.rules.widow = 0;
    }
}

/// ハイフネーション：欧文の語を音節で分けられ、そこで改行すると前の行の末尾にハイフンを置く。
#[test]
fn hyphenation() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 9);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let para = build(&s, &para_of(vec![text("typesetting")]));
    assert!(para.units.len() > 1, "語が音節に分かれる");
    assert!(para.seams.iter().all(|s| s.hyphen && s.breakable));
    assert!(!para.hyphen_glyphs.is_empty());
    // 改行しなければ、分けない語と同じ幅。
    let whole = {
        let mut t = s.clone();
        t.rules.hyphenate = false;
        build(&t, &para_of(vec![text("typesetting")]))
    };
    assert_eq!(whole.units.len(), 1);
    let sum: Sp = para.units.iter().map(|u| u.width).sum();
    assert_eq!(sum, whole.units[0].width);
    // 狭い行では、語の中で改行し、ハイフンを描く。
    let doc = Document {
        counters: vec![],
        settings: s.clone(),
        blocks: vec![Block::Paragraph(para_of(vec![text("あいうえおか typesetting")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let glyphs: usize = layout.pages[0]
        .items
        .iter()
        .map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) => r.glyphs.len(),
            _ => 0,
        })
        .sum();
    // 和文六字＋欧文 11 字＋ハイフン一つ。
    assert_eq!(glyphs, 6 + 11 + 1);
}

/// 任意のハイフン（U+00AD）：字形を置かず、書いた位置だけで分ける（パターンは使わない。`hyphenate` によらない）。
#[test]
fn soft_hyphen() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 9);
    s.rules.indent = Length::Abs(Sp::ZERO);
    for hyphenate in [true, false] {
        s.rules.hyphenate = hyphenate;
        let para = build(&s, &para_of(vec![text("type\u{AD}setting")]));
        assert_eq!(para.units.len(), 2, "書いた位置だけで分ける");
        assert!(para.seams.iter().all(|s| s.hyphen && s.breakable));
        let plain = build(&s, &para_of(vec![text("typesetting")]));
        let sum: Sp = para.units.iter().map(|u| u.width).sum();
        let plain_sum: Sp = plain.units.iter().map(|u| u.width).sum();
        assert_eq!(sum, plain_sum, "任意のハイフンは幅を持たない");
    }
    // 語の端の任意のハイフンは分けない。
    s.rules.hyphenate = false;
    assert_eq!(build(&s, &para_of(vec![text("\u{AD}type\u{AD}")])).units.len(), 1);
    // 狭い行では書いた位置で改行し、ハイフンを描く。任意のハイフンの字形は描かない。
    let glyphs = |t: &str| {
        let doc = Document {
            counters: vec![],
            settings: s.clone(),
            blocks: vec![Block::Paragraph(para_of(vec![text(t)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
        layout.pages[0]
            .items
            .iter()
            .map(|i| match i {
                crate::display::DisplayItem::Glyphs(r) => r.glyphs.len(),
                _ => 0,
            })
            .sum::<usize>()
    };
    assert_eq!(glyphs("あいうえおか type\u{AD}setting"), 6 + 11 + 1);
    assert_eq!(glyphs("type\u{AD}set"), 7);
    // 語の最後の英字が ASCII でなくても、語の途中で切らない（panic しない）。
    s.rules.hyphenate = true;
    assert_eq!(build(&s, &para_of(vec![text("café.")])).units.len(), 1);
}

/// 強制改行：必ずそこで改行し、前の行は空けない。段落の先頭・末尾と、続けて書いた二つ目以降は無視する。
#[test]
fn forced_line_break() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    let measure = Sp(em.0 * 10);
    let br = || inline(InlineKind::LineBreak);
    let para = build(&s, &para_of(vec![br(), text("あいう"), br(), br(), text("えおかきくけこさしすせそ"), br()]));
    assert_eq!(para.units.len(), 15);
    assert!(para.seams[2].forced && para.seams.iter().filter(|s| s.forced).count() == 1);
    for method in [Method::Greedy, Method::Optimal] {
        assert_eq!(line::break_lines(&para, measure, method), vec![2, 12, 14], "{method:?}");
    }
    // 強制改行の前の行は空けない（ベタのまま）。
    let set = line::set_line(&para, 0, 2, measure);
    assert_eq!(set.positions, vec![Sp::ZERO, em, Sp(em.0 * 2)]);
}

/// ルビの掛けの別の処理法（JLReq §3.3.8 の注）：漢字・仮名のどれにも二分まで・掛けない、前の始め括弧類への掛け。
#[test]
fn ruby_overhang_options() {
    use crate::settings::{BracketOverhang, RubyOverhang};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let q = Sp(em.0 / 4);
    // 一字の親文字に四字のルビ（2 em）：前後に 0.5 em ずつはみ出す。
    let kerns = |s: &Settings, before: &str| {
        let p = build(s, &para_of(vec![text(before), mono_ruby("頁", "ぺえじい", None), text("の")]));
        (p.seams[0].mid.kern, p.seams[1].mid.kern)
    };
    assert_eq!(kerns(&s, "漢"), (Sp::ZERO, -q - q));
    assert_eq!(kerns(&s, "「"), (-q - q, -q - q));
    s.rules.ruby.overhang = RubyOverhang::Half;
    assert_eq!(kerns(&s, "漢"), (-q, -q));
    s.rules.ruby.overhang = RubyOverhang::None;
    assert_eq!(kerns(&s, "漢"), (Sp::ZERO, Sp::ZERO));
    s.rules.ruby.overhang = RubyOverhang::Jlreq;
    s.rules.ruby.opening_bracket = BracketOverhang::Half;
    assert_eq!(kerns(&s, "「").0, -q);
    s.rules.ruby.opening_bracket = BracketOverhang::None;
    assert_eq!(kerns(&s, "「").0, Sp::ZERO);
}

/// 行頭・行末に親文字の端を揃える方法（JLReq §3.3.8）：行頭ではルビの先頭を、行末では末尾を親文字に揃える。
#[test]
fn ruby_base_line_edges() {
    use crate::settings::RubyLineEdge;
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let em = s.ja_font_size();
    let measure = Sp(em.0 * 20);
    // 行の字形の位置（行頭から）。
    let place = |para: &Para| -> Vec<Sp> {
        let set = line::set_line(para, 0, para.units.len() - 1, measure);
        let shifts: std::collections::HashMap<u32, Sp> =
            para::split_shifts(para, set.start..=set.last, &set.positions).into_iter().collect();
        (set.start..=set.last)
            .flat_map(|u| para.units[u].glyphs.clone().map(move |g| (u, g)))
            .map(|(u, g)| {
                set.positions[u] + para.glyphs[g as usize].inline + shifts.get(&g).copied().unwrap_or_default()
            })
            .collect()
    };
    let head = || para_of(vec![mono_ruby("頁", "ぺえじい", None), text("の")]);
    let tail = || para_of(vec![text("の"), mono_ruby("頁", "ぺえじい", None)]);
    let group = || {
        let kind = RubyKind::Group { base: "頁頁".into(), ruby: "ぺえじぺえじ".into() };
        para_of(vec![Inline {
            kind: InlineKind::Ruby(Ruby::new(kind)),
            source: SourceSpan::default(),
            style: Default::default(),
        }])
    };
    let h = Sp(em.0 / 2);
    // 原則：ルビの端を行頭・行末に揃える（親文字はルビの中央）。
    assert_eq!(place(&build(&s, &head()))[..2], [h, Sp::ZERO]);
    assert_eq!(place(&build(&s, &tail()))[1..3], [em, h]);
    assert_eq!(place(&build(&s, &group()))[..2], [Sp(em.0 / 4), Sp(em.0 * 7 / 4)]);
    s.rules.ruby.line_edge = RubyLineEdge::Base;
    let p = place(&build(&s, &head()));
    assert_eq!((p[0], p[1], p[5]), (Sp::ZERO, Sp::ZERO, em + h));
    let p = place(&build(&s, &tail()));
    assert_eq!((p[1], p[2]), (em + h, h));
    // グループルビ：行頭（段落の先頭）なら先頭を揃え、親文字の字間と残りの空きを 1 : 1。
    assert_eq!(place(&build(&s, &group()))[..2], [Sp::ZERO, Sp(em.0 * 3 / 2)]);
    // 段落の途中の行頭：「あいう」で一行（3 em）、次の行の頭のルビの親文字を行頭に揃える。
    let para = build(&s, &para_of(vec![text("あいう"), mono_ruby("頁", "ぺえじい", None), text("の")]));
    let m = Sp(em.0 * 3);
    assert_eq!(line::break_lines(&para, m, Method::Greedy), vec![2, 4]);
    let set = line::set_line(&para, 3, 4, m);
    let shifts: std::collections::HashMap<u32, Sp> =
        para::split_shifts(&para, 3..=4, &set.positions).into_iter().collect();
    let g = para.units[3].glyphs.start;
    let at = |g: u32| set.positions[0] + para.glyphs[g as usize].inline + shifts.get(&g).copied().unwrap_or_default();
    assert_eq!((at(g), at(g + 1)), (Sp::ZERO, Sp::ZERO));
}

/// 割注を括弧で囲まずに、決まった空きで本文と分ける方法（JLReq §3.4.2 の注）。
#[test]
fn warichu_fixed_gap() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    s.rules.warichu_gap = Some(Length::Zw(Scaled(32768)));
    let p = build(&s, &para_of(vec![text("本"), warichu_of("注記"), text("文")]));
    let (n, h) = (p.units.len(), Sp(em.0 / 2));
    assert_eq!(n, 4);
    assert_eq!((p.seams[0].mid.kern, p.seams[2].mid.kern), (h, h));
    // 行末・行頭には残らない。
    assert_eq!((p.seams[0].end.kern, p.seams[2].head.kern), (Sp::ZERO, Sp::ZERO));
    // 割注括弧のある側は空けない。
    let p = build(&s, &para_of(vec![text("本（"), warichu_of("注記"), text("）文")]));
    assert!(
        p.seams.iter().all(|seam| seam.mid.kern <= Sp::ZERO),
        "{:?}",
        p.seams.iter().map(|s| s.mid.kern).collect::<Vec<_>>()
    );
}

/// 字形の並びの文字列（コピー・PDF の文字の情報のため）：本文の字形の文字列を読む順につなぐと原稿の文字列に
/// なる（段落の始まりと強制改行は `'\n'`、欧文の語の間は `' '`）。ルビ・圏点・行末のハイフンは別の役割の並び。
#[test]
fn run_text() {
    use crate::display::{DisplayItem, RunRole};
    use crate::doc::TcyPart;
    let Some(f) = fonts() else { return };
    let mut hyphens = 0;
    for direction in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), direction, 9);
        s.rules.indent = Length::Abs(Sp::ZERO);
        let first = para_of(vec![
            text("「吾輩」は"),
            mono_ruby("猫", "ねこ", None),
            text("である。typesetting hyphenation"),
            inline(InlineKind::LineBreak),
            inline(InlineKind::Emphasis { text: "大事".into(), mark: None }),
            inline(InlineKind::Warichu("注 a b".into())),
            inline(InlineKind::TateChuYoko(vec![TcyPart::Text("12".into())])),
        ]);
        let doc = Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(first), Block::Paragraph(para_of(vec![text("次")]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let mut by_role = std::collections::HashMap::<RunRole, String>::new();
        for page in &layout.pages {
            for item in &page.items {
                let DisplayItem::Glyphs(r) = item else { continue };
                let out = by_role.entry(r.role).or_default();
                for k in 0..r.glyphs.len() {
                    out.push_str(r.glyph_text(k));
                }
                assert!(r.glyphs.windows(2).all(|w| w[0].cluster <= w[1].cluster), "クラスタは減らない");
            }
        }
        assert_eq!(
            by_role[&RunRole::Text],
            "\n「吾輩」は猫である。typesetting hyphenation\n大事注 a b12\n次",
            "{direction:?}"
        );
        assert_eq!(by_role[&RunRole::Ruby], "ねこ");
        assert_eq!(by_role[&RunRole::Emphasis].chars().count(), 2);
        let hyphen = by_role.get(&RunRole::Hyphen).map_or("", String::as_str);
        assert!(hyphen.chars().all(|c| c == '-'), "{direction:?}");
        hyphens += hyphen.len();
    }
    assert!(hyphens > 0, "語の中で改行してハイフンを足す場合を含む");
}

/// 空き行（[`Block::BlankLines`]）は行の送りを n 行ぶん占める。
#[test]
fn blank_lines() {
    let Some(f) = fonts() else { return };
    let first_y = |blank: Option<u32>| {
        let mut blocks = vec![Block::Paragraph(para_of(vec![text("前")]))];
        blocks.extend(blank.map(Block::BlankLines));
        blocks.push(Block::Paragraph(para_of(vec![text("後")])));
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), Direction::Yoko, 9),
            blocks,
            script_lang: None,
            spans: Vec::new(),
        };
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
        glyph_of(&layout, "後").2.0 - glyph_of(&layout, "前").2.0
    };
    let pitch = 10 * 65536 * 7 / 4;
    assert_eq!(first_y(None), pitch);
    assert_eq!(first_y(Some(2)), 3 * pitch);
}

/// ダッシュ：U+2014 も全角の字形（`fwid`）で組み、続けた二つの字面の間は罫で埋められる（JLReq §3.1.10）。
/// 罫は [`Rules::connect_dashes`] のときだけ（既定は切）。縦組でも同じ。
#[test]
fn dashes() {
    use crate::display::DisplayItem;
    let Some(f) = fonts() else { return };
    for direction in [Direction::Yoko, Direction::Tate] {
        for connect in [true, false] {
            for dash in ["——", "――"] {
                let mut s = settings(f.clone(), direction, 9);
                s.rules.indent = Length::Abs(Sp::ZERO);
                s.rules.connect_dashes = connect;
                let doc = Document {
                    counters: vec![],
                    settings: s,
                    blocks: vec![Block::Paragraph(para_of(vec![text(&format!("あ{dash}い"))]))],
                    script_lang: None,
                    spans: Vec::new(),
                };
                let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
                let items = &layout.pages[0].items;
                let rules = items.iter().filter(|i| matches!(i, DisplayItem::Rule(_))).count();
                assert_eq!(rules, usize::from(connect), "{direction:?} {dash}");
                // 二つのダッシュは全角で並ぶ（縦組の正立の字は字の原点が字面の中にあるので、ダッシュの間だけ見る）。
                let along: Vec<Sp> = items
                    .iter()
                    .filter_map(|i| match i {
                        DisplayItem::Glyphs(r) => Some(r),
                        _ => None,
                    })
                    .flat_map(|r| r.glyphs.iter().map(|g| if direction == Direction::Tate { g.y } else { g.x }))
                    .collect();
                assert_eq!(along.len(), 4);
                assert_eq!(along[2].0 - along[1].0, 10 * 65536, "{direction:?} {dash} {along:?}");
            }
        }
    }
}

/// 字の位置（本文の字形の中で、文字列が `t` で始まる最初の字形の（ページ、x、y、大きさ、回転））。
fn glyph_of(layout: &crate::Layout, t: &str) -> (usize, Sp, Sp, Sp, crate::Rotation) {
    use crate::display::DisplayItem;
    // ページなしのモードの区画（ブロックごと）は、続けて並べた位置にする：横組は下へ、縦組は左へ。
    // 横組の区画は幅（行長）が、縦組の区画は高さがそろう。
    // どちらもそろうとき（どの区画も同じ大きさ）は、行長のほうが長い向き。
    let same = |f: fn(&crate::Page) -> Sp| layout.pages.iter().all(|p| f(p) == f(&layout.pages[0]));
    let yoko = match (same(|p| p.width), same(|p| p.height)) {
        (true, false) => true,
        (false, _) => false,
        (true, true) => layout.pages.first().is_some_and(|p| p.width > p.height),
    };
    let (mut dx, mut dy) = (Sp::ZERO, Sp::ZERO);
    for (n, page) in layout.pages.iter().enumerate() {
        let unpaged = page.place.is_none() && page.folio.is_none();
        // 縦組の区画の字の位置は区画の右端から測るので、最初の区画の右端にそろえるよう、二つ目からはこの区画の
        // 幅まで含めて左へずらす。
        if unpaged && !yoko && n > 0 {
            dx += page.width;
        }
        for item in page.all_items() {
            let DisplayItem::Glyphs(r) = item else { continue };
            for (k, g) in r.glyphs.iter().enumerate() {
                if r.glyph_text(k).trim_start_matches(['\n', ' ']).starts_with(t) {
                    return if unpaged {
                        (0, g.x - dx, g.y + dy, r.size, r.rotation)
                    } else {
                        (n, g.x, g.y, r.size, r.rotation)
                    };
                }
            }
        }
        if unpaged && yoko {
            dy += page.height;
        }
    }
    panic!("`{t}` がない");
}

fn heading_of(text_: &str, lines: u32, size: Scaled) -> Block {
    Block::Heading(crate::Heading {
        paragraph: para_of(vec![text(text_)]),
        level: 1,
        size,
        lines,
        ..Default::default()
    })
}

/// 副題（JLReq §4.1.6）：主見出しの後ろに、主見出しの字の大きさの二分を空けて置き、主見出しと副題の全体を
/// 行取りの領域の中央に置く。
#[test]
fn heading_subtitle() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let layout = |sub: bool| {
            let mut h = match heading_of("見", 4, Scaled(65536 * 2)) {
                Block::Heading(h) => h,
                _ => unreachable!(),
            };
            if sub {
                h.subtitle = Some(crate::Subtitle {
                    paragraph: para_of(vec![text("副")]),
                    size: Scaled(65536 * 4 / 3),
                    gap: None,
                });
            }
            let doc = Document {
                counters: vec![],
                settings: settings(f.clone(), direction, 20),
                blocks: vec![Block::Heading(h), Block::Paragraph(para_of(vec![text("本")]))],
                script_lang: None,
                spans: Vec::new(),
            };
            Engine::new().layout(&doc, Mode::Preview { focus: None })
        };
        // 行送りの方向の位置（横組は y の下向き、縦組は x の左向きを正にする）。
        let block = |l: &crate::Layout, t: &str| {
            let g = glyph_of(l, t);
            if direction == Direction::Yoko { (g.2, g.3) } else { (Sp(-g.1.0), g.3) }
        };
        let alone = layout(false);
        let with = layout(true);
        let (m0, main) = block(&alone, "見");
        let (m, _) = block(&with, "見");
        let (sub, sub_size) = block(&with, "副");
        assert_eq!((main, sub_size), (Sp(20 * pt), Sp(10 * pt).scale(Scaled(65536 * 4 / 3))), "{direction:?}");
        // 本文の位置は変わらない（行取りの中）。
        assert_eq!(block(&alone, "本").0, block(&with, "本").0, "{direction:?}");
        // 全体を行取りの中央に置くので、主見出しは（空き＋副題）の半分だけ前へ動く：(10 + 40/3) / 2 pt。
        let shift = (m0 - m).0 as f64 / pt as f64;
        assert!((shift - (10.0 + 40.0 / 3.0) / 2.0).abs() < 0.1, "{direction:?}: {shift}");
        // 副題は主見出しの後ろ（字の位置は基準線なので、中心の間 26.7 pt より少し違う）。
        let d = (sub - m).0 as f64 / pt as f64;
        assert!(d > 20.0 && d < 30.0, "{direction:?}: {d}");
    }
}

/// 見出しの位置の指定：`offset` は行取りの始めから見出しの始めまで（はみ出せば後ろに重ねる）、副題の `gap` は
/// 主見出しの終わりから副題の始めまで。
#[test]
fn heading_offset_and_subtitle_gap() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let layout = |offset: Option<Length>, gap: Option<Length>| {
            let Block::Heading(mut h) = heading_of("見", 4, Scaled(65536 * 2)) else { unreachable!() };
            h.offset = offset;
            h.subtitle = Some(crate::Subtitle { paragraph: para_of(vec![text("副")]), size: Scaled::ONE, gap });
            let doc = Document {
                counters: vec![],
                settings: settings(f.clone(), direction, 20),
                blocks: vec![Block::Heading(h), Block::Paragraph(para_of(vec![text("本")]))],
                script_lang: None,
                spans: Vec::new(),
            };
            Engine::new().layout(&doc, Mode::Preview { focus: None })
        };
        // 行送りの方向の位置（横組は y の下向き、縦組は x の左向きを正にする）。
        let block = |l: &crate::Layout, t: &str| {
            let g = glyph_of(l, t);
            if direction == Direction::Yoko { g.2 } else { Sp(-g.1.0) }
        };
        let abs = |p: i64| Some(Length::Abs(Sp(p * pt)));
        // 始めから 0 と 5 pt：見出しは 5 pt 動く。中央に置いたものより前。
        let (zero, five, center) = (layout(abs(0), None), layout(abs(5), None), layout(None, None));
        assert_eq!(block(&five, "見") - block(&zero, "見"), Sp(5 * pt), "{direction:?}");
        assert!(block(&zero, "見") < block(&center, "見"), "{direction:?}");
        // 本文の位置は変わらない（行取りは増やさない）。行取りより遠くへ置いても同じ。
        let far = layout(abs(200), None);
        assert_eq!(block(&far, "本"), block(&center, "本"), "{direction:?}");
        assert!(block(&far, "見") > block(&center, "本"), "はみ出して後ろに重ねる：{direction:?}");
        // 副題の間：既定（主見出し 20 pt の二分 = 10 pt）から 3 pt にすると、主見出しと副題の間が 7 pt 縮む。
        let (wide, near) = (layout(abs(0), None), layout(abs(0), abs(3)));
        let d = |l: &crate::Layout| block(l, "副") - block(l, "見");
        assert_eq!(d(&wide) - d(&near), Sp(7 * pt), "{direction:?}");
    }
}

/// 同行見出し（JLReq §4.1.9）：すぐ後ろの段落の先頭に置き、本文との間を全角空ける。行取りは使わない。
#[test]
fn run_in_heading() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let run_in = |t: &str| {
        Block::Heading(crate::Heading {
            paragraph: para_of(vec![text(t)]),
            lines: 5,
            form: crate::HeadingForm::RunIn,
            ..Default::default()
        })
    };
    let mut s = settings(f.clone(), Direction::Yoko, 20);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let doc = Document {
        counters: vec![],
        settings: s.clone(),
        blocks: vec![run_in("見出"), Block::Paragraph(para_of(vec![text("本文")])), run_in("末")],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let (mi, hon, sue) = (glyph_of(&l, "見"), glyph_of(&l, "本"), glyph_of(&l, "末"));
    // 同じ行に、見出しの 2 字と全角の空きの後ろに本文。
    assert_eq!(mi.2, hon.2);
    assert_eq!(hon.1 - mi.1, Sp(30 * pt));
    // 後ろに段落がなければ、見出しだけの段落（次の行。行取りの 5 行は取らない）。
    assert_eq!(sue.2 - hon.2, Sp(175 * pt / 10));
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);

    // 見出しと本文の注は、一つにした段落の中で出てくる順に番号を振る。
    let note = |t: &str| Inline {
        kind: InlineKind::Note(crate::Note { kind: crate::NoteKind::Endnote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let mut h = match run_in("見") {
        Block::Heading(h) => h,
        _ => unreachable!(),
    };
    h.paragraph.inlines.push(note("甲"));
    let doc = Document {
        counters: vec![],
        settings: s,
        blocks: vec![Block::Heading(h), Block::Paragraph(para_of(vec![text("本"), note("乙")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let all: String = l
        .pages
        .iter()
        .flat_map(|p| p.all_items())
        .filter_map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) => Some(r.text.clone()),
            _ => None,
        })
        .collect();
    let (a, b) = (all.find("甲").expect("甲"), all.find("乙").expect("乙"));
    assert!(a < b, "{all}");
    assert!(all.contains('1') && all.contains('2'), "{all}");
}

/// 窓見出し（JLReq §4.1.10）：本文の段落の先頭に、本文の字の大きさの二分下げて置き、本文は見出しの領域と
/// 全角の空きだけ下げて回り込む。7 字以上は 2 行に分けて 3 行取り。
#[test]
fn cut_in_heading() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let head = |t: &str| {
            Block::Heading(crate::Heading {
                paragraph: para_of(vec![text(t)]),
                form: crate::HeadingForm::CutIn,
                lines: 3,
                ..Default::default()
            })
        };
        let mut s = settings(f.clone(), direction, 20);
        s.rules.indent = Length::Abs(Sp::ZERO);
        let body = "本".to_string() + &"文".repeat(60) + "終";
        let doc = Document {
            counters: vec![],
            settings: s.clone(),
            blocks: vec![head("見出しの文字列が長い"), Block::Paragraph(para_of(vec![text(&body)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        // (字詰め方向, 行送り方向)。縦組は行送りを左向きを正にする。
        let pos = |t: &str| {
            let g = glyph_of(&l, t);
            if direction == Direction::Yoko { (g.1, g.2) } else { (g.2, Sp(-g.1.0)) }
        };
        let (mi, no, ga, hon) = (pos("見"), pos("の"), pos("長"), pos("本"));
        let near = |a: Sp, b: f64| (a.0 as f64 / pt as f64 - b).abs() < 1.0;
        // 見出しは 2 行（10 字を 5 字ずつ）、行の間は字の大きさの四分（2.5 pt）。
        assert_eq!((no.1, ga.0), (mi.1, no.0), "{direction:?}");
        assert_eq!(ga.1 - mi.1, Sp(125 * pt / 10), "{direction:?}");
        // 見出しの字下げは二分（5 pt）、本文は 二分＋領域（5 字＝ 50 pt）＋全角（10 pt）。
        assert!(near(hon.0 - mi.0, 60.0), "{direction:?}: {mi:?} {hon:?}");
        assert!(direction == Direction::Tate || near(mi.0, 5.0), "{mi:?}");
        // 2 行は 3 行取り（行送り 17.5 pt）の中央：2 行の中心は本文の 2 行目の中心。
        assert!(near(mi.1 + ga.1 - hon.1 - hon.1, 2.0 * 17.5), "{direction:?}: {mi:?} {ga:?} {hon:?}");
        // 4 行目からは行頭から：最後の字の行（5 行目）は行頭から組まれている。
        let fin = pos("終");
        assert!(near(fin.1 - hon.1, 4.0 * 17.5), "{direction:?}: {fin:?}");

        // 行取り 1 行に 2 行の見出し：行取りは増やさず（2 行目から行頭）、見出しは行取りの始めにそろえる。
        let mut h = match head("見出しの文字列が長い") {
            Block::Heading(h) => h,
            _ => unreachable!(),
        };
        h.lines = 1;
        let doc = Document {
            counters: vec![],
            settings: s.clone(),
            blocks: vec![Block::Heading(h), Block::Paragraph(para_of(vec![text(&body)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let pos = |t: &str| {
            let g = glyph_of(&l, t);
            if direction == Direction::Yoko { (g.1, g.2) } else { (g.2, Sp(-g.1.0)) }
        };
        let (mi2, hon2, fin2) = (pos("見"), pos("本"), pos("終"));
        assert!(near(hon2.1 - mi2.1, 0.0), "{direction:?}: {mi2:?} {hon2:?}");
        assert!(near(fin2.1 - hon2.1, 3.0 * 17.5), "{direction:?}: {fin2:?}");
    }
}

/// 見出しの中の約物の空き（JLReq §4.1.2）：始め括弧類の前と、終わり括弧類・読点類の後ろの二分を、四分か
/// ベタにできる。
#[test]
fn heading_punctuation() {
    use crate::HeadingPunctuation as P;
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for (punct, want) in [(P::Normal, 20), (P::Quarter, 175), (P::Solid, 15)] {
        let mut h = match heading_of("", 1, Scaled::ONE) {
            Block::Heading(h) => h,
            _ => unreachable!(),
        };
        h.paragraph = para_of(vec![text("見「出」、し")]);
        h.punctuation = punct;
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), Direction::Yoko, 20),
            blocks: vec![Block::Heading(h)],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let x = |t: &str| glyph_of(&l, t).1;
        let want = if want > 100 { Sp(want * pt / 10) } else { Sp(want * pt) };
        // 「見」から「出」まで：全角＋（前の空き＋始め括弧の字面の二分）。
        assert_eq!(x("出") - x("見"), want, "{punct:?}");
        // 「出」から「し」まで：全角＋終わり括弧と読点（字面の二分ずつと、その後ろの空き）。
        let after = x("し") - x("出");
        let base = Sp(20 * pt);
        let extra = match punct {
            P::Normal => Sp(5 * pt),
            P::Quarter => Sp(25 * pt / 10),
            P::Solid => Sp(0),
        };
        assert_eq!(after, base + extra, "{punct:?}");
    }
}

/// 見出しは行取りの行数を占め、その中央に置く。収まらなければ行取りを増やす（JLReq §4.1.6）。
#[test]
fn heading_lines() {
    let Some(f) = fonts() else { return };
    let pitch = 10 * 65536 * 7 / 4;
    let layout = |blocks| {
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), Direction::Yoko, 9),
            blocks,
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&doc, Mode::Preview { focus: None })
    };
    // 三行取り：見出しは 2 行目（0 始まりで 1）の位置、続く本文は 4 行目。
    let l = layout(vec![
        Block::Paragraph(para_of(vec![text("前")])),
        heading_of("見", 3, Scaled::ONE),
        Block::Paragraph(para_of(vec![text("後")])),
    ]);
    let (y0, yh, y1) = (glyph_of(&l, "前").2, glyph_of(&l, "見").2, glyph_of(&l, "後").2);
    assert_eq!((yh.0 - y0.0, y1.0 - y0.0), (2 * pitch, 4 * pitch));
    // 本文の二倍の字の二行（間は二分）：20 + 10 + 20 = 50 pt は 1 行取りに収まらないが、行取りは増やさず
    // （続く本文は次の行）、見出しは行取りの始めにそろえて後ろに重ねる。
    let mut h = para_of(vec![text("見"), inline(InlineKind::LineBreak), text("出")]);
    h.style.align = crate::Align::Start;
    let l = layout(vec![
        Block::Paragraph(para_of(vec![text("前")])),
        Block::Heading(crate::Heading {
            paragraph: h,
            level: 1,
            size: Scaled(2 * 65536),
            lines: 1,
            ..Default::default()
        }),
        Block::Paragraph(para_of(vec![text("後")])),
    ]);
    let (a, b) = (glyph_of(&l, "見"), glyph_of(&l, "出"));
    assert_eq!((a.3, b.2.0 - a.2.0), (Sp(20 * 65536), 30 * 65536));
    assert_eq!(glyph_of(&l, "後").2.0 - glyph_of(&l, "前").2.0, 2 * pitch);

    // 続けて掲げる見出し（§4.1.6）：すぐ前が見出しなら `lines_after_heading` の行取り。
    let mut second = match heading_of("中", 3, Scaled::ONE) {
        Block::Heading(h) => h,
        _ => unreachable!(),
    };
    second.lines_after_heading = Some(2);
    let l = layout(vec![
        Block::Paragraph(para_of(vec![text("前")])),
        heading_of("大", 3, Scaled::ONE),
        Block::Heading(second.clone()),
        Block::Paragraph(para_of(vec![text("後")])),
    ]);
    assert_eq!(glyph_of(&l, "後").2.0 - glyph_of(&l, "前").2.0, 6 * pitch);
    // 単独なら三行取りのまま。
    let l = layout(vec![
        Block::Paragraph(para_of(vec![text("前")])),
        Block::Heading(second),
        Block::Paragraph(para_of(vec![text("後")])),
    ]);
    assert_eq!(glyph_of(&l, "後").2.0 - glyph_of(&l, "前").2.0, 4 * pitch);
}

/// ページの末尾の見出し（JLReq §4.1.7）：行取りが残っていなければ、また後ろに本文が入らなければ次のページへ
/// 送る。縦組の偶数ページは末尾に置いておく（設定で送れる）。
#[test]
fn heading_at_page_end() {
    let Some(f) = fonts() else { return };
    let page = |direction, blank: u32, lines: u32, keep: bool| {
        let mut s = settings(f.clone(), direction, 9);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
            lines_per_page: 4,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: crate::Pagination::for_direction(direction),
            columns: crate::Columns::default(),
        };
        s.rules.heading.keep_at_even_page_end = keep;
        let blocks = vec![
            Block::BlankLines(blank),
            heading_of("見", lines, Scaled::ONE),
            Block::Paragraph(para_of(vec![text("後")])),
        ];
        let l = Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        );
        glyph_of(&l, "見").0
    };
    for d in [Direction::Yoko, Direction::Tate] {
        // 三行取りに二行しか残らない。
        assert_eq!(page(d, 2, 3, true), 1, "{d:?}");
        // 二行取りは収まるが、後ろに本文が入らない（一ページ目は奇数ページ）。
        assert_eq!(page(d, 2, 2, true), 1, "{d:?}");
        // 余裕があれば置く。
        assert_eq!(page(d, 1, 2, true), 0, "{d:?}");
    }
    // 二ページ目（偶数ページ）の末尾：縦組は置いておく。
    assert_eq!(page(Direction::Tate, 6, 2, true), 1);
    assert_eq!(page(Direction::Tate, 6, 2, false), 2);
    assert_eq!(page(Direction::Yoko, 6, 2, true), 2);

    // 続けて掲げる見出し（§4.1.6）は分けない：二つ目の後ろに本文が入らなければ、一つ目も送る。
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 4,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let blocks = vec![
        Block::BlankLines(2),
        heading_of("大", 1, Scaled::ONE),
        heading_of("中", 1, Scaled::ONE),
        Block::Paragraph(para_of(vec![text("後")])),
    ];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert_eq!((glyph_of(&l, "大").0, glyph_of(&l, "中").0), (1, 1));
}

/// 中扉・半扉（JLReq §4.1.2）：改丁して中身を版面の中央に置き、ノンブルを置かない。中扉は裏を白ページにする。
/// `Block::NoFolio` は次の要素のページのノンブルを置かない。
#[test]
fn title_pages_and_no_folio() {
    use crate::{TitleItem, TitlePage, TitlePageKind};
    let Some(f) = fonts() else { return };
    let layout = |kind: TitlePageKind, extra: Vec<Block>| {
        let mut s = settings(f.clone(), Direction::Yoko, 9);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
            lines_per_page: 6,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: crate::Pagination {
                folio_marks: vec![crate::FolioMark::new(crate::FolioPosition::CenterBottom)],
                ..crate::Pagination::for_direction(Direction::Yoko)
            },
            columns: crate::Columns::default(),
        };
        let heading = match heading_of("扉", 1, Scaled::ONE) {
            Block::Heading(h) => h,
            _ => unreachable!(),
        };
        let mut blocks = vec![
            Block::Paragraph(para_of(vec![text("前")])),
            Block::TitlePage(TitlePage {
                content: vec![TitleItem::Heading(heading), TitleItem::Paragraph(para_of(vec![text("著")]))],
                kind,
                folio: false,
            }),
            Block::Paragraph(para_of(vec![text("後")])),
        ];
        blocks.extend(extra);
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let l = layout(TitlePageKind::Full, vec![]);
    // 前 は 1 ページ目（奇数）、扉は改丁で 3 ページ目、裏は白ページ、後 は 5 ページ目。
    assert_eq!((glyph_of(&l, "前").0, glyph_of(&l, "扉").0, glyph_of(&l, "後").0), (0, 2, 4));
    // 中身（見出しの一行と段落の一行）は 6 行の版面の 3・4 行目。
    let line = |t: &str| (glyph_of(&l, t).2 - glyph_of(&l, "前").2).0 / (10 * 65536 * 7 / 4);
    assert_eq!((line("扉"), line("著")), (2, 3));
    // ノンブル：扉のページには置かない。ほかの本文のページには置く。
    let has_folio = |l: &crate::Layout, p: usize| !l.pages[p].decorations.is_empty();
    assert!(has_folio(&l, 0) && !has_folio(&l, 2) && has_folio(&l, 4));
    // 半扉：裏から始める。
    let l = layout(TitlePageKind::Half, vec![]);
    assert_eq!(glyph_of(&l, "後").0, 3);
    // `NoFolio`：次の要素のページ。
    let l = layout(
        TitlePageKind::Half,
        vec![Block::PageBreak(crate::PageBreak::Page), Block::NoFolio, Block::Paragraph(para_of(vec![text("終")]))],
    );
    let p = glyph_of(&l, "終").0;
    assert_eq!(p, 4);
    assert!(has_folio(&l, 3) && !has_folio(&l, p)); // 見出しのない扉：空き行も中身として中央に置く（3 行の中身は 2〜4 行目、段落は 4 行目）。
    let l = layout(
        TitlePageKind::Full,
        vec![Block::TitlePage(TitlePage {
            content: vec![TitleItem::BlankLines(2), TitleItem::Paragraph(para_of(vec![text("献")]))],
            ..TitlePage::default()
        })],
    );
    assert_eq!(glyph_of(&l, "献").0, 6);
    let line = |t: &str| (glyph_of(&l, t).2 - glyph_of(&l, "前").2).0 / (10 * 65536 * 7 / 4);
    assert_eq!(line("献"), 3);
}

/// 添え字（JLReq §3.7.1）：親文字の後ろにベタで続け、字の大きさと位置はフォントの OS/2（原ノ味・TeX Gyre
/// Termes は大きさ 0.6、上付き 0.35 字上げ、下付き 0.075 字下げ）。縦組では回して、上付きは右へ。
#[test]
fn scripts() {
    let Some(f) = fonts() else { return };
    let size = Sp(10 * 65536);
    let small = Sp(10 * 39321); // 10 pt × 0.6（39321/65536）
    for direction in [Direction::Yoko, Direction::Tate] {
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 20),
            blocks: vec![Block::Paragraph(para_of(vec![
                text("面積"),
                inline(InlineKind::Scripted(ScriptedBase {
                    base: "m".into(),
                    after: vec![ScriptColumn::sup("2")],
                    ..Default::default()
                })),
                text("と"),
                inline(InlineKind::Scripted(ScriptedBase {
                    base: "H".into(),
                    after: vec![ScriptColumn::sub("2")],
                    ..Default::default()
                })),
            ]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let (m, two) = (glyph_of(&l, "m"), glyph_of(&l, "2"));
        let h = glyph_of(&l, "H");
        assert_eq!((m.3, two.3), (size, small), "{direction:?}");
        match direction {
            Direction::Yoko => {
                assert_eq!(m.2.0 - two.2.0, 35 * 65536 / 10, "上付きは 3.5 pt 上");
                assert!(two.1 > m.1);
            }
            Direction::Tate => {
                assert_eq!(
                    (m.4, two.4, h.4),
                    (crate::Rotation::Clockwise90, crate::Rotation::Clockwise90, crate::Rotation::Clockwise90)
                );
                assert!(two.1 > m.1, "上付きは右");
                assert!(two.2 > m.2);
            }
        }
        // 文字列は親文字・添え字の順。
        let all: String = l.pages[0]
            .items
            .iter()
            .filter_map(|i| match i {
                crate::display::DisplayItem::Glyphs(r) => Some(r.text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(all.trim_start(), "面積m2とH2");
    }
}

/// 縦中横の中の添え字（JLReq §3.7.1 の注）：横組と同じに組んで、一字分の縦中横にする。
#[test]
fn scripts_in_tatechuyoko() {
    use crate::TcyPart;
    let Some(f) = fonts() else { return };
    let em = Sp(10 * 65536);
    let m2 = ScriptedBase { base: "m".into(), after: vec![ScriptColumn::sup("2")], ..Default::default() };
    let doc = Document {
        counters: vec![],
        settings: settings(f.clone(), Direction::Tate, 20),
        blocks: vec![Block::Paragraph(para_of(vec![
            text("面"),
            inline(InlineKind::TateChuYoko(vec![TcyPart::Scripted(m2)])),
            text("積"),
        ]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let (men, m, two, seki) = (glyph_of(&l, "面"), glyph_of(&l, "m"), glyph_of(&l, "2"), glyph_of(&l, "積"));
    // 回さずに横に並べ、上付きは右で 3.5 pt 上。
    assert_eq!((m.4, two.4), (crate::Rotation::Upright, crate::Rotation::Upright));
    assert!(two.1 > m.1);
    assert_eq!(m.2.0 - two.2.0, 35 * 65536 / 10);
    // 縦中横は一字分：前後の字の間は二字分。親文字の基準線はその間にある。
    assert_eq!(seki.2 - men.2, em + em);
    assert!(men.2 < m.2 && m.2 < seki.2);
    assert_eq!(m.3, em);
}

/// 重ねる添え字と前に付く添え字（JLReq §3.7.1）：上下に重ねた列は同じ位置から始まり、前の列は親文字の側に
/// 揃え、外側の列ほど前に置く。
#[test]
fn stacked_and_prefixed_scripts() {
    let Some(f) = fonts() else { return };
    for direction in [Direction::Yoko, Direction::Tate] {
        let s = ScriptedBase {
            base: "X".into(),
            // 前：親文字に近い列が「b」の下付き、外側が「a」の上付きと「cd」の下付きを重ねた列。
            before: vec![ScriptColumn::sub("b"), ScriptColumn { sup: Some("a".into()), sub: Some("cd".into()) }],
            // 後ろ：「1」の上付きと「2」の下付きを重ね、続けて「3」の上付き。
            after: vec![ScriptColumn { sup: Some("1".into()), sub: Some("2".into()) }, ScriptColumn::sup("3")],
        };
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 20),
            blocks: vec![Block::Paragraph(para_of(vec![text("あ"), inline(InlineKind::Scripted(s))]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        // 行の方向の位置（横組は x、縦組は y）。
        let at = |t: &str| {
            let g = glyph_of(&l, t);
            if direction == Direction::Yoko { g.1 } else { g.2 }
        };
        let (a, b, c, d, x) = (at("a"), at("b"), at("c"), at("d"), at("X"));
        let (one, two, three) = (at("1"), at("2"), at("3"));
        assert_eq!(one, two, "{direction:?}：重ねた列は同じ位置から");
        assert!(three > one && x < one, "{direction:?}");
        assert!(c < a && a < b && b < x, "{direction:?}：外側の列が前、短い方は親文字の側");
        // 「a」は「cd」の幅の列の右端に揃う：「a」は「d」と同じ位置（同じ大きさの欧文の字の幅がほぼ同じなら）。
        assert!(a >= d - Sp(65536) && a <= d + Sp(65536), "{direction:?}: a={a:?} d={d:?}");
    }
}

/// ページの左右（JLReq §2.6.1）とノンブル：左右は本の中の物理的な位置と綴じ方で決まり、版面はノドから測る。
/// ノンブルはページの数とは別に数える。
#[test]
fn page_sides_and_folios() {
    use crate::{Binding, Folio, FolioStyle, PagePlace, PageSide, Pagination};
    let Some(f) = fonts() else { return };
    let gutter = Sp(10 * 65536);
    let width = Sp(200 * 65536);
    let layout = |direction, pagination: Pagination| {
        let mut s = settings(f.clone(), direction, 9);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width, height: Sp(200 * 65536) },
            lines_per_page: 4,
            head: Sp(10 * 65536),
            gutter,
            pagination,
            columns: crate::Columns::default(),
        };
        let blocks = vec![
            Block::Paragraph(para_of(vec![text("甲")])),
            Block::BlankLines(3),
            Block::Paragraph(para_of(vec![text("乙")])),
        ];
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let places = |l: &crate::Layout| l.pages.iter().map(|p| p.place.map(|p| (p.number, p.side))).collect::<Vec<_>>();

    // 縦組・右綴じ：1 ページ目は左ページで、ノドは右。最初の行（甲）は右端の近く。
    let l = layout(Direction::Tate, Pagination::for_direction(Direction::Tate));
    assert_eq!(places(&l), [Some((1, PageSide::Left)), Some((2, PageSide::Right))]);
    let (x1, x2) = (glyph_of(&l, "甲").1, glyph_of(&l, "乙").1);
    assert!(x1 > Sp(width.0 / 2) && x2 < Sp(width.0 / 2), "{x1:?} {x2:?}");
    assert_eq!(l.pages[1].folio, Some(Folio { number: 2, style: FolioStyle::Arabic }));

    // 2 ページ目から始めると左右が入れ替わる。ノンブルはページの位置と別に数える。
    let p = Pagination {
        first_page: 2,
        folio: crate::Numbering { start: 5, style: FolioStyle::RomanLower, ..Default::default() },
        ..Pagination::for_direction(Direction::Tate)
    };
    let l = layout(Direction::Tate, p.clone());
    assert_eq!(places(&l), [Some((2, PageSide::Right)), Some((3, PageSide::Left))]);
    assert!(glyph_of(&l, "甲").1 < Sp(width.0 / 2));
    assert_eq!(l.pages.iter().map(|p| p.folio.unwrap().label()).collect::<Vec<_>>(), ["v", "vi"]);
    assert!(!l.pages[0].place.unwrap().is_recto());

    // 横組・左綴じ：1 ページ目は右ページで、ノドは左。
    let l = layout(Direction::Yoko, Pagination::for_direction(Direction::Yoko));
    assert_eq!(places(&l), [Some((1, PageSide::Right)), Some((2, PageSide::Left))]);
    assert_eq!(glyph_of(&l, "甲").1, gutter + Sp(10 * 65536)); // 字下げ一字
    assert!(glyph_of(&l, "乙").1 > Sp(width.0 / 2));
    // 横組を右綴じにする（縦組の本の後ろの索引など）：1 ページ目は左ページ。
    let p = Pagination { binding: Binding::Right, ..Pagination::for_direction(Direction::Yoko) };
    assert_eq!(layout(Direction::Yoko, p).pages[0].place, Some(PagePlace { number: 1, side: PageSide::Left }));

    // ページなしのモードには左右もノンブルもない。
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Unpaged;
    let blocks = vec![Block::Paragraph(para_of(vec![text("甲")]))];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert_eq!((l.pages[0].place, l.pages[0].folio), (None, None));
}

/// ノンブルの書き方。
#[test]
fn folio_labels() {
    use crate::{Folio, FolioStyle};
    let label = |number, style| Folio { number, style }.label();
    assert_eq!(label(107, FolioStyle::Arabic), "107");
    assert_eq!(label(107, FolioStyle::Kanji), "一〇七");
    assert_eq!(label(1994, FolioStyle::RomanLower), "mcmxciv");
    assert_eq!(label(4, FolioStyle::RomanLower), "iv");
    assert_eq!(label(0, FolioStyle::RomanLower), "");
}

/// 別行の引用（JLReq §4.5.3、§4.2.4）：字を小さくし行間を狭めて組み、前後の本文との間には基本版面の行間を取る。
/// 後ろの本文は基本版面の行の位置に戻す（半端は引用の後ろ）。引用が版面の末尾に来たら末尾に接するように送る
/// （半端は引用の前）。
#[test]
fn quotes() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    // 本文 10 pt、行送り 17.5 pt（行間 7.5 pt）。引用は 0.8 倍（8 pt、行間 6 pt、行送り 14 pt）で 2 字下げ。
    let layout = |lines_per_page, before: &[&str]| {
        let mut s = settings(f.clone(), Direction::Yoko, 20);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(300 * pt), height: Sp(300 * pt) },
            lines_per_page,
            head: Sp(10 * pt),
            gutter: Sp(10 * pt),
            pagination: crate::Pagination::for_direction(Direction::Yoko),
            columns: crate::Columns::default(),
        };
        let mut blocks: Vec<Block> = before.iter().map(|t| Block::Paragraph(para_of(vec![text(t)]))).collect();
        blocks.push(Block::Quote(crate::Quote {
            blocks: vec![para_of(vec![text("引")]), para_of(vec![text("用")])]
                .into_iter()
                .map(Block::Paragraph)
                .collect(),
            size: Scaled(65536 * 4 / 5),
            start_indent: Length::Zw(Scaled(2 * 65536)),
            ..crate::Quote::default()
        }));
        blocks.push(Block::Paragraph(para_of(vec![text("後")])));
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let y = |l: &crate::Layout, t| glyph_of(l, t).2.0;
    let q = Scaled(65536 * 4 / 5);
    let (qsize, qlead) = (Sp(10 * pt).scale(q).0, Sp(75 * pt / 10).scale(q).0);

    // 版面の中ほど：前 0、引 17.5（10 + 7.5）、用 31.5（+ 8 + 6）、後 47 → 行の位置の 52.5。
    let l = layout(10, &["前"]);
    let (a, b) = (glyph_of(&l, "前"), glyph_of(&l, "引"));
    assert_eq!(y(&l, "後") - a.2.0, 3 * 175 * pt / 10);
    assert_eq!(y(&l, "用") - b.2.0, qsize + qlead);
    assert_eq!(b.3, Sp(qsize));
    // 字下げ：引用の 2 字（本文の字の大きさ）＋段落の字下げ 1 字（引用の字の大きさ）。
    assert_eq!(b.1 - a.1, Sp(20 * pt + qsize - 10 * pt));
    let mid = b.2.0 - a.2.0;

    // 版面の末尾（4 行、62.5 pt）：引 35、用 49（終わり 57）。後は次のページへ移り、引用を 5.5 pt 送る。
    let l = layout(4, &["前", "次"]);
    assert_eq!(glyph_of(&l, "後").0, 1);
    let end = 35 * pt + 2 * qsize + qlead;
    assert_eq!(y(&l, "引") - y(&l, "前"), mid + 35 * pt / 2 + (625 * pt / 10 - end));
    assert_eq!(y(&l, "用") - y(&l, "引"), qsize + qlead);
}

/// ページの飾り：組み込みのノンブル（JLReq §2.6.1）の位置、逆ノンブル、利用者の飾り（柱と罫）。
#[test]
fn folio_marks_and_decorations() {
    use crate::{
        Canvas, DisplayItem, FolioMark, FolioOrder, FolioPosition, FolioStyle, Numbering, PageInfo, PageSide,
        Pagination, Rect, TextStyle,
    };
    let Some(f) = fonts() else { return };
    let pt = 65536;
    // 横組・左綴じ、200 pt 四方、天とノド 10 pt、9 字 × 4 行。1 ページ目は右ページ。
    let doc = |direction, marks: Vec<FolioMark>| {
        let mut s = settings(f.clone(), direction, 9);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * pt), height: Sp(200 * pt) },
            lines_per_page: 4,
            head: Sp(10 * pt),
            gutter: Sp(10 * pt),
            pagination: Pagination { folio_marks: marks, ..Pagination::for_direction(direction) },
            columns: crate::Columns::default(),
        };
        let blocks = vec![
            heading_of("章", 1, Scaled::ONE),
            Block::Paragraph(para_of(vec![text("甲")])),
            Block::BlankLines(4),
            Block::Heading(crate::Heading {
                paragraph: para_of(vec![text("節")]),
                level: 2,
                size: Scaled::ONE,
                lines: 1,
                ..Default::default()
            }),
            Block::Paragraph(para_of(vec![text("乙")])),
        ];
        Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() }
    };
    // 字形の並びのうち、文字列が `t` のもの（ページ、最初の字形の位置、字の大きさ）。
    let runs = |l: &crate::Layout, t: &str| {
        let mut v = Vec::new();
        for (n, page) in l.pages.iter().enumerate() {
            for item in page.all_items() {
                if let DisplayItem::Glyphs(r) = item
                    && r.text.trim_start_matches('\n') == t
                {
                    v.push((n, r.glyphs[0].x, r.glyphs[0].y, r.glyphs.last().unwrap().x));
                }
            }
        }
        v
    };
    // 版面：横 90 pt、縦 10 + 3 × 17.5 = 62.5 pt。右ページは x = 10、左ページは x = 100。天は 10。
    let bottom = 10 * pt + 625 * pt / 10;
    let marks = vec![
        FolioMark::new(FolioPosition::ForeEdgeBottom),
        FolioMark {
            prefix: "(".into(),
            suffix: ")".into(),
            numbering: Some(Numbering { start: 100, style: FolioStyle::Arabic, order: FolioOrder::Descending }),
            ..FolioMark::new(FolioPosition::CenterTop)
        },
        FolioMark { size: Scaled(65536 / 2), ..FolioMark::new(FolioPosition::GutterBottom) },
    ];
    let l = Engine::new().layout(&doc(Direction::Yoko, marks), Mode::Preview { focus: None });
    assert_eq!(l.pages.len(), 2);
    // 小口・地：右ページ（1）は版面の右端に末尾を、左ページ（2）は左端に先頭を揃える。地は全角（10 pt）空ける。
    let one = runs(&l, "1");
    let two = runs(&l, "2");
    assert_eq!(one.len(), 2, "小口と隠しノンブル：{one:?}");
    let fore1 = one.iter().find(|r| r.1 > Sp(50 * pt)).unwrap();
    assert!(fore1.1 < Sp(100 * pt) && fore1.1 > Sp(90 * pt), "{fore1:?}");
    assert!(fore1.2 > Sp(bottom + 10 * pt) && fore1.2 <= Sp(bottom + 20 * pt), "{fore1:?}");
    let fore2 = two.iter().find(|r| r.1 < Sp(150 * pt)).unwrap();
    assert_eq!(fore2.1, Sp(100 * pt));
    // ノド・地（隠しノンブル）：右ページは左端（ノド側）に、半分の大きさで。
    let hidden1 = one.iter().find(|r| r.1 < Sp(50 * pt)).unwrap();
    assert_eq!(hidden1.1, Sp(10 * pt));
    assert!(hidden1.2 < fore1.2);
    // 逆ノンブル：100 から減る。天の中央、版面の上に全角空ける。
    let (c1, c2) = (runs(&l, "(100)"), runs(&l, "(99)"));
    assert_eq!((c1.len(), c2.len(), c1[0].0, c2[0].0), (1, 1, 0, 1));
    assert!(c1[0].2 < Sp(0) + Sp(10 * pt) && c1[0].2 > Sp(-10 * pt), "{c1:?}");
    let centre = |r: &(usize, Sp, Sp, Sp)| r.1.0 + (r.3.0 - r.1.0) / 2;
    assert!((centre(&c1[0]) - 55 * pt).abs() < 5 * pt, "{c1:?}");

    // 縦組の小口の余白（縦組の漢数字）：左ページ（1 ページ目）は版面の左の外に、行間だけ空けて。
    let mark = FolioMark::new(FolioPosition::ForeEdgeSideBottom);
    let mut d = doc(Direction::Tate, vec![mark]);
    if let PageMode::Paged { pagination, .. } = &mut d.settings.page.mode {
        pagination.folio.style = FolioStyle::Kanji;
    }
    let l = Engine::new().layout(&d, Mode::Preview { focus: None });
    let k = glyph_of(&l, "一");
    // 版面は x = 200 - 10 - 62.5 = 127.5 から。行間は 7.5 pt、字の中心は 127.5 - 7.5 - 5 = 115。
    assert_eq!(k.0, 0);
    assert!((k.1.0 - 115 * pt).abs() < 6 * pt, "{k:?}");
    assert!(k.2 > Sp(10 * pt + 80 * pt) && k.2 <= Sp(100 * pt), "{k:?}");

    // 利用者の飾り：柱（左ページに章、右ページに節）と、その下の罫。
    let deco = |page: &PageInfo<'_>, canvas: &mut Canvas<'_>| {
        let level = if page.place().side == PageSide::Left { 1 } else { 2 };
        let Some(h) = page.heading(level) else { return };
        let t = canvas.typeset(&format!("柱{h}"), TextStyle { direction: crate::Direction::Yoko, size: Scaled::ONE });
        let b = page.text_block();
        let y = b.y - Sp(20 * pt);
        canvas.put(&t, (page.fore_edge_x(), y));
        canvas.rule(Rect { x: b.x, y: y + t.thickness(), width: b.width, height: Sp(pt / 4) });
        assert_eq!(page.headings_here().count(), 1);
    };
    let l = Engine::new().layout_with(&doc(Direction::Yoko, vec![]), Mode::Preview { focus: None }, &deco);
    // 1 ページ目（右ページ）は節がまだないので柱なし。2 ページ目（左ページ）は章。
    assert!(runs(&l, "柱章").iter().all(|r| r.0 == 1) && runs(&l, "柱章").len() == 1);
    assert!(runs(&l, "柱節").is_empty());
    let rules = |n: usize| l.pages[n].decorations.iter().filter(|i| matches!(i, DisplayItem::Rule(_))).count();
    assert_eq!((rules(0), rules(1)), (0, 1));
    // 飾りは本文の表示リストに入れない。
    assert!(l.pages.iter().all(|p| p.items.iter().all(|i| !matches!(i, DisplayItem::Rule(_)))));
}

/// 改ページ・改丁（JLReq §4.1.4）：新しいページから始め、改丁・偶数ページ起こしでは白ページを入れる。直前の
/// ページの末尾は空けておく（§4.1.5）。
#[test]
fn page_breaks() {
    use crate::{FolioMark, FolioPosition, PageBreak, Pagination};
    let Some(f) = fonts() else { return };
    let layout = |first_page: u32, blocks: Vec<Block>| {
        let mut s = settings(f.clone(), Direction::Tate, 9);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
            lines_per_page: 4,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: Pagination {
                first_page,
                folio_marks: vec![FolioMark::new(FolioPosition::CenterBottom)],
                ..Pagination::for_direction(Direction::Tate)
            },
            columns: crate::Columns::default(),
        };
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let p = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    let br = Block::PageBreak;
    let pages = |l: &crate::Layout| l.pages.len();

    // 改ページ：次のページへ。
    let l = layout(1, vec![p("甲"), br(PageBreak::Page), p("乙")]);
    assert_eq!((pages(&l), glyph_of(&l, "乙").0), (2, 1));
    // 改丁：1 ページ目（奇数）の次の奇数ページは 3 ページ目。間の 2 ページ目は白ページで、ノンブルも置かない。
    let l = layout(1, vec![p("甲"), br(PageBreak::Recto), p("乙")]);
    assert_eq!((pages(&l), glyph_of(&l, "乙").0), (3, 2));
    assert!(l.pages[1].items.is_empty() && l.pages[1].decorations.is_empty());
    assert!(!l.pages[0].decorations.is_empty() && !l.pages[2].decorations.is_empty());
    assert_eq!(l.pages[2].folio.unwrap().number, 3);
    // 偶数ページ起こし：2 ページ目。
    let l = layout(1, vec![p("甲"), br(PageBreak::Verso), p("乙")]);
    assert_eq!((pages(&l), glyph_of(&l, "乙").0), (2, 1));
    // ページの先頭の改ページは何もしない。偶数ページから始まる文書の先頭の改丁は、白ページを一つ入れる。
    let l = layout(1, vec![br(PageBreak::Page), p("甲")]);
    assert_eq!(pages(&l), 1);
    let l = layout(2, vec![br(PageBreak::Recto), p("甲")]);
    assert_eq!((pages(&l), glyph_of(&l, "甲").0), (2, 1));
    // 続けて書いたものは後のものを使う。後ろに何もない改ページは何もしない。
    let l = layout(1, vec![p("甲"), br(PageBreak::Page), br(PageBreak::Recto), p("乙"), br(PageBreak::Page)]);
    assert_eq!((pages(&l), glyph_of(&l, "乙").0), (3, 2));
    // 直前のページの末尾は空けておく：引用を版面の末尾へ送らない。
    let quote = || {
        Block::Quote(crate::Quote {
            blocks: vec![para_of(vec![text("引")])].into_iter().map(Block::Paragraph).collect(),
            size: Scaled(65536 * 4 / 5),
            ..crate::Quote::default()
        })
    };
    let alone = layout(1, vec![p("前"), quote()]);
    let broken = layout(1, vec![p("前"), quote(), br(PageBreak::Page), p("後")]);
    assert_eq!(glyph_of(&alone, "引").1, glyph_of(&broken, "引").1);
}

/// 段組（JLReq §2.2.4）：段は横組で左から右、縦組で上から下に並び、どの段も同じ行の位置を使う。改段、改ページの
/// 直前のページ（§4.1.5。横組は各段の行数を揃える）、段抜きの見出し（§4.1.11）。
#[test]
fn columns() {
    use crate::{Columns, HeadingSpan, PageBreak, Pagination};
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let pitch = 175 * pt / 10;
    // 一段 3 字（30 pt）、段間 2 字（20 pt）の 2 段組。右ページ（横組の 1 ページ目）の版面は x = 10 から。
    let layout_with = |direction, lines: u32, balance: bool, blocks: Vec<Block>| {
        let mut s = settings(f.clone(), direction, 3);
        s.rules.indent = Length::Abs(Sp::ZERO);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * pt), height: Sp(200 * pt) },
            lines_per_page: lines,
            head: Sp(10 * pt),
            gutter: Sp(10 * pt),
            pagination: Pagination::for_direction(direction),
            columns: Columns { count: 2, gap: Length::Zw(Scaled(2 * 65536)), balance },
        };
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let layout = |direction, lines, blocks| layout_with(direction, lines, true, blocks);
    let paras =
        |ts: &str| ts.chars().map(|c| Block::Paragraph(para_of(vec![text(&c.to_string())]))).collect::<Vec<_>>();
    let at = |l: &crate::Layout, t: &str| {
        let g = glyph_of(l, t);
        (g.0, g.1, g.2)
    };

    // 流し込み：一二三は 1 段目、四五六は 2 段目、七は次のページ。
    let l = layout(Direction::Yoko, 3, paras("一二三四五六七"));
    let (one, four) = (at(&l, "一"), at(&l, "四"));
    assert_eq!((four.0, four.1 - one.1, four.2), (0, Sp(50 * pt), one.2));
    assert_eq!(at(&l, "七").0, 1);
    // 縦組では 2 段目は下。
    let l = layout(Direction::Tate, 3, paras("一二三四"));
    let (one, four) = (at(&l, "一"), at(&l, "四"));
    assert_eq!((four.1, four.2 - one.2), (one.1, Sp(50 * pt)));

    // 改段。
    let mut b = paras("一");
    b.push(Block::PageBreak(PageBreak::Column));
    b.extend(paras("二"));
    let l = layout(Direction::Yoko, 3, b);
    assert_eq!(at(&l, "二"), (0, at(&l, "一").1 + Sp(50 * pt), at(&l, "一").2));

    // 改ページの直前のページ：横組は各段の行数を揃える（一二｜三四）。縦組は揃えない（一二三｜四）。
    for d in [Direction::Yoko, Direction::Tate] {
        let mut b = paras("一二三四");
        b.push(Block::PageBreak(PageBreak::Page));
        b.extend(paras("後"));
        let l = layout(d, 3, b);
        let (one, three) = (at(&l, "一"), at(&l, "三"));
        let expected = match d {
            Direction::Yoko => (one.1 + Sp(50 * pt), one.2),
            Direction::Tate => (one.1 - Sp(2 * pitch), one.2),
        };
        assert_eq!((three.1, three.2), expected, "{d:?}");
        assert_eq!(at(&l, "後").0, 1);
    }

    // 改段のある帯と、そろえを切った文書は揃えない：最後の段を空けられる（一二三｜空）。
    let col = || Block::PageBreak(PageBreak::Column);
    let page = || Block::PageBreak(PageBreak::Page);
    let mut b = paras("一");
    b.push(col());
    b.extend(paras("二三"));
    b.push(page());
    b.extend(paras("後"));
    let l = layout(Direction::Yoko, 3, b);
    assert_eq!((at(&l, "三").0, at(&l, "三").1), (0, at(&l, "一").1 + Sp(50 * pt)), "改段の後ろは 2 段目に続ける");
    let mut b = paras("一二三");
    b.push(page());
    b.extend(paras("後"));
    let l = layout_with(Direction::Yoko, 3, false, b);
    assert_eq!(at(&l, "三").1, at(&l, "一").1, "揃えなければ 1 段目に三行");
    assert_eq!(at(&l, "後").0, 1);
    // 続けた改段は段を空ける：一｜空｜（次のページ）二。ページの先頭の改段は何もしない。
    let mut b = vec![col()];
    b.extend(paras("一"));
    b.extend([col(), col()]);
    b.extend(paras("二"));
    let l = layout(Direction::Yoko, 3, b);
    assert_eq!(at(&l, "一").0, 0);
    let first = l.pages[1].region(crate::Region::Column(0)).unwrap();
    assert_eq!((at(&l, "二").0, at(&l, "二").1), (1, first.x), "次のページの 1 段目");

    // 段抜きの見出し：前の本文は見出しの前で折り返し（一二｜三四）、見出しはその後ろに版面の全体の幅で置く。
    let heading = |t: &str| {
        Block::Heading(crate::Heading {
            paragraph: para_of(vec![text(t)]),
            span: HeadingSpan::All,
            ..Default::default()
        })
    };
    let mut b = paras("一二三四");
    b.push(heading("見出"));
    b.extend(paras("後"));
    let l = layout(Direction::Yoko, 6, b);
    let (one, three, mi, after) = (at(&l, "一"), at(&l, "三"), at(&l, "見"), at(&l, "後"));
    assert_eq!((three.1, three.2), (one.1 + Sp(50 * pt), one.2));
    assert_eq!((mi.0, mi.1, mi.2), (0, one.1, one.2 + Sp(2 * pitch)));
    assert_eq!((after.1, after.2), (one.1, one.2 + Sp(3 * pitch)));
    // 見出しの後ろに本文が入らなければ次のページの先頭へ。
    let mut b = paras("一二三四五");
    b.push(heading("見出"));
    b.extend(paras("後"));
    let l = layout(Direction::Yoko, 3, b);
    assert_eq!((at(&l, "見").0, at(&l, "見").2), (1, at(&l, "一").2));

    // 段抜きの引用（論文の要旨）：見出しと同じに、前の本文を折り返し、版面の全体の幅で置く。引用の中の注は
    // 後ろの段の脚注に回す。
    let quote = Block::Quote(crate::Quote {
        blocks: vec![para_of(vec![text("要旨")]), para_of(vec![text("続")])]
            .into_iter()
            .map(Block::Paragraph)
            .collect(),
        span: true,
        ..Default::default()
    });
    let mut b = paras("一二三四");
    b.push(quote);
    b.extend(paras("後"));
    let l = layout(Direction::Yoko, 6, b);
    let (one, yo, zoku, after) = (at(&l, "一"), at(&l, "要"), at(&l, "続"), at(&l, "後"));
    assert_eq!((yo.0, yo.1, yo.2), (0, one.1, one.2 + Sp(2 * pitch)));
    assert_eq!((zoku.1, zoku.2), (one.1, one.2 + Sp(3 * pitch)));
    assert_eq!((after.1, after.2), (one.1, one.2 + Sp(4 * pitch)));
    // 段の幅（3 字）より長い要旨も、版面の全体の幅（8 字）で一行に組む。
    let quote = Block::Quote(crate::Quote {
        blocks: vec![para_of(vec![text("長長長長長長長末")])].into_iter().map(Block::Paragraph).collect(),
        span: true,
        ..Default::default()
    });
    let l = layout(Direction::Yoko, 6, vec![quote]);
    assert_eq!(at(&l, "末").2, at(&l, "長").2, "一行に収まる");
}

/// 上書きのフォント：範囲の字は上書きのフォントで組み、そのフォントに字形がなければ主のフォントに戻る。
#[test]
#[allow(clippy::single_range_in_vec_init)]
fn font_overrides() {
    let Some(mut f) = fonts() else { return };
    // 数字だけを和文のフォントで、仮名を（仮名を持たない）欧文のフォントで上書きする。
    f.overrides = vec![
        FontRule { font: f.ja.clone(), chars: Some(vec!['0'..='9']) },
        FontRule { font: f.latin.clone(), chars: Some(vec!['\u{3041}'..='\u{309F}']) },
    ];
    let s = settings(f, Direction::Yoko, 20);
    let para = build(&s, &para_of(vec![text("あ12ab")]));
    let faces: Vec<_> = para.glyphs.iter().map(|g| g.face).collect();
    let first_override = faces[1];
    assert_eq!(faces[0], FaceSel::JA, "仮名は上書きのフォントに字形がないので主のフォント");
    assert_eq!((faces[2], faces[3], faces[4]), (first_override, FaceSel::LATIN, FaceSel::LATIN));
    assert!(first_override != FaceSel::JA && first_override != FaceSel::LATIN);
    assert!(para.problems.is_empty(), "{:?}", para.problems);
    // 結果には上書きのフォントも含まれる（重複は除く）。
    let doc = Document {
        counters: vec![],
        settings: s,
        blocks: vec![Block::Paragraph(para_of(vec![text("あ12ab")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert_eq!(layout.fonts.len(), 2);
    assert!(layout.diagnostics.is_empty());
}

/// 代替のフォント：主のフォントに字形がない字だけを、代替のフォントで組む。どれにもなければ診断を返す。
#[test]
fn font_fallback() {
    let Some(mut f) = fonts() else { return };
    // 欧文のフォントになく、和文のフォントにある欧文の字（キリル文字など）。
    let faces = std::collections::HashMap::from([
        (f.ja.id(), Face::load(&f.ja).unwrap()),
        (f.latin.id(), Face::load(&f.latin).unwrap()),
    ]);
    let primaries = Fonts::new(&f, &faces);
    let missing =
        |sel, c: char| primaries.shape(&c.to_string(), crate::shape::Flow::Horizontal, false, sel)[0].gid == 0;
    let found = ('\u{0100}'..='\u{2FFF}')
        .find(|&c| jlreq::classify(c).is_western() && missing(FaceSel::LATIN, c) && !missing(FaceSel::JA, c));
    let Some(c) = found else { return };
    let src = format!("a{c}b");
    let s = settings(f.clone(), Direction::Yoko, 20);
    let without = build(&s, &para_of(vec![text(&src)]));
    assert_eq!(without.problems.len(), 1);
    f.fallback = vec![FontRule::all(f.ja.clone())];
    let s = settings(f, Direction::Yoko, 20);
    let with = build(&s, &para_of(vec![text(&src)]));
    assert!(with.problems.is_empty(), "{:?}", with.problems);
    // `c` の字形（`a` の次のクラスタ）だけが代替のフォント。
    let a = with.glyphs[0].cluster;
    for g in &with.glyphs {
        let fallback = g.face != FaceSel::LATIN && g.face != FaceSel::JA;
        assert_eq!(fallback, g.cluster == a + 1, "{c:?}: {g:?}");
    }
    assert!(with.glyphs.iter().all(|g| g.gid != 0));
}

/// 書いている途中の段落の行分割（`Settings::focus_breaking`）：段落最適化を選ぶと、`focus` を付けても付けないときと
/// 同じに組む。貪欲法（既定）では、改行の位置が違う段落で結果が変わる。
#[test]
fn focus_breaking() {
    use crate::LineBreaking;
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 10);
    let measure = Sp(s.ja_font_size().0 * 10);
    // 貪欲法と段落最適化で改行の位置が違う段落を探す。
    let candidates = [
        "あいう、えおかきくけこさしすせそ。たちつてとなにぬねのはひふへほまみむめも、やゆよらりるれろわをん。",
        "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。",
    ];
    let Some(src) = candidates.iter().find(|t| {
        let p = build(&s, &para_of(vec![text(t)]));
        line::break_lines(&p, measure, Method::Greedy) != line::break_lines(&p, measure, Method::Optimal)
    }) else {
        panic!("貪欲法と段落最適化で改行が違う段落がない");
    };
    let run = |breaking, focus| {
        let mut s = s.clone();
        s.focus_breaking = breaking;
        let doc = Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(para_of(vec![text(src)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        format!("{:?}", Engine::new().layout(&doc, Mode::Preview { focus }).pages)
    };
    let unfocused = run(LineBreaking::Greedy, None);
    assert_eq!(run(LineBreaking::Optimal, Some(0)), unfocused);
    assert_ne!(run(LineBreaking::Greedy, Some(0)), unfocused);
}

/// 注（JLReq §4.2）：番号の書き方、合印の幅（行の中は幅を取り、行間は取らない）、後注を置く位置、見出しで番号を
/// 1 に戻すこと。
#[test]
fn notes() {
    use crate::{MarkPlacement, Note, NoteKind, NoteNumberStyle, NoteReset};
    let Some(f) = fonts() else { return };
    // 番号の書き方（§4.2.2）。
    let mut n = crate::NoteSettings::for_direction(Direction::Yoko).endnote.numbering;
    assert_eq!(n.label(12), "12)");
    n.suffix.clear();
    n.style = NoteNumberStyle::Symbols;
    assert_eq!((n.label(1), n.label(3), n.label(8)), ("*".into(), "‡".into(), "**".into()));
    n.style = NoteNumberStyle::Kanji;
    assert_eq!(n.label(10), "一〇");
    assert_eq!(crate::NoteSettings::for_direction(Direction::Tate).endnote.numbering.label(3), "（3）");

    let note = |t: &str| Inline {
        kind: InlineKind::Note(Note { kind: NoteKind::Endnote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let width = |p: &Para| p.units.iter().map(|u| u.width).fold(Sp::ZERO, |a, b| a + b);
    // 合印の幅（§4.2.3）。
    for direction in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), direction, 20);
        let plain = width(&build(&s, &para_of(vec![text("猫")])));
        let inline = width(&build(&s, &para_of(vec![text("猫"), note("注")])));
        assert!(inline > plain, "{direction:?}");
        s.notes.endnote.mark = MarkPlacement::Interlinear;
        let interlinear = build(&s, &para_of(vec![text("猫"), note("注")]));
        assert_eq!((width(&interlinear), interlinear.units.len()), (plain, 1), "{direction:?}");
    }

    // 後注は `Endnotes` の位置に置き、残りは文書の末尾に置く。番号は大見出しで 1 に戻す。
    let mut s = settings(f, Direction::Yoko, 20);
    s.notes.endnote.numbering.reset = NoteReset::Heading(1);
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("壱"), note("甲")])),
        Block::Endnotes,
        heading_of("見出", 1, Scaled::ONE),
        Block::Paragraph(para_of(vec![text("弐"), note("乙")])),
    ];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let mut diagnostics = Vec::new();
    let prepared = crate::notes::prepare(&doc, Sp(200 * 65536), Sp(10 * 65536), |_| Sp::ZERO, &mut diagnostics);
    assert_eq!((prepared.numbers(0), prepared.numbers(1), prepared.numbers(2)), (&[1][..], &[][..], &[1][..]));
    assert!(diagnostics.is_empty());
    let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let y = |t: &str| glyph_of(&layout, t).2;
    assert!(y("壱") < y("甲") && y("甲") < y("見") && y("弐") < y("乙"));
    // 後注は小さい字で組む。
    assert!(glyph_of(&layout, "甲").3 < glyph_of(&layout, "壱").3);
}

/// 横組の脚注（JLReq §4.2.5）：合印のあるページの版面の末尾に接して置き、前に区切りの罫を引く。入りきらない
/// 脚注の行は次のページの脚注の領域の先頭に回す。
#[test]
fn footnotes() {
    use crate::display::DisplayItem;
    use crate::{Note, NoteKind, Pagination};
    let Some(f) = fonts() else { return };
    let pt = 65536;
    // 一行 10 字（100 pt）、6 行（版面 97.5 pt）。脚注は 8 pt、行間 4 pt。
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * pt), height: Sp(200 * pt) },
        lines_per_page: 6,
        head: Sp(10 * pt),
        gutter: Sp(10 * pt),
        pagination: Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let footnote = |t: &str| Inline {
        kind: InlineKind::Note(Note { kind: NoteKind::Footnote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let layout = |blocks| {
        Engine::new().layout(
            &Document { counters: vec![], settings: s.clone(), blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let rules = |l: &crate::Layout, page: usize| {
        l.pages[page].items.iter().filter(|i| matches!(i, DisplayItem::Rule(_))).count()
    };

    // 短い脚注：同じページの末尾に、罫の後ろに置く。
    let l = layout(vec![Block::Paragraph(para_of(vec![text("壱"), footnote("甲")]))]);
    assert_eq!(l.pages.len(), 1);
    let (_, _, y_body, size_body, _) = glyph_of(&l, "壱");
    let (page, _, y_note, size_note, _) = glyph_of(&l, "甲");
    assert_eq!(page, 0);
    assert!(size_note < size_body && y_note > y_body + Sp(60 * pt), "版面の末尾に置く：{y_note:?}");
    assert_eq!(rules(&l, 0), 1);
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    // 罫から段の末尾までが注の領域。脚注はその中、本文はその外。
    let notes = l.pages[0].region(crate::Region::Notes(0)).expect("注の領域");
    let block = l.pages[0].region(crate::Region::TextBlock).unwrap();
    assert_eq!((notes.x, notes.width, notes.y + notes.height), (block.x, block.width, block.y + block.height));
    assert!(notes.y < y_note && y_body < notes.y, "{notes:?}");

    // 長い脚注（7 行）：入るだけ（6 行）を置き、残りを次のページに回す。
    let long = format!("乙{}終", "あ".repeat(64));
    let l = layout(vec![Block::Paragraph(para_of(vec![text("弐"), footnote(&long)]))]);
    assert_eq!((glyph_of(&l, "乙").0, glyph_of(&l, "終").0), (0, 1));
    assert_eq!((rules(&l, 0), rules(&l, 1)), (1, 1));
    // 回るのが最後の一行だけになるので、その前の行も一緒に回す（字間を詰める余地がない）。
    let lines_on = |l: &crate::Layout, page: usize| {
        let mut ys: Vec<Sp> = l.pages[page]
            .all_items()
            .filter_map(|i| match i {
                DisplayItem::Glyphs(r) if r.size < Sp(9 * pt) => {
                    r.glyphs.first().map(|g| g.y).filter(|&y| y > Sp(40 * pt))
                }
                _ => None,
            })
            .collect();
        ys.sort();
        ys.dedup();
        ys.len()
    };
    assert_eq!((lines_on(&l, 0), lines_on(&l, 1)), (5, 2));

    // 読点を詰めれば 6 行に入る脚注：追い込んで、次のページに回さない。
    let squeezable = format!("乙{}終", "あ、".repeat(37));
    let l = layout(vec![Block::Paragraph(para_of(vec![text("弐"), footnote(&squeezable)]))]);
    assert_eq!((glyph_of(&l, "乙").0, glyph_of(&l, "終").0), (0, 0));
    assert_eq!(l.pages.len(), 1);
}

/// 縦組の傍注（JLReq §4.2.6）：見開きの奇数ページの左端にまとめ、偶数ページの注もそこへ回す。最後のページ
/// では、偶数ページでも本文の後ろに置く。
#[test]
fn sidenotes() {
    use crate::{Note, NoteKind, Pagination};
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let mut s = settings(f, Direction::Tate, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * pt), height: Sp(200 * pt) },
        lines_per_page: 6,
        head: Sp(10 * pt),
        gutter: Sp(10 * pt),
        pagination: Pagination::for_direction(Direction::Tate),
        columns: crate::Columns::default(),
    };
    let sidenote = |t: &str| Inline {
        kind: InlineKind::Note(Note { kind: NoteKind::Sidenote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let fill = || Block::Paragraph(para_of(vec![text(&"あ".repeat(50))]));
    // 1 ページ目（奇数）は 5 行、2 ページ目（偶数）に「弐」と傍注、3 ページ目（奇数）に続き、4 ページ目に「参」。
    let blocks = vec![
        fill(),
        Block::Paragraph(para_of(vec![text("弐"), sidenote("甲")])),
        fill(),
        fill(),
        Block::Paragraph(para_of(vec![text("参"), sidenote("乙")])),
    ];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (p_mark, ..) = glyph_of(&l, "弐");
    let (p_note, x_note, ..) = glyph_of(&l, "甲");
    assert_eq!((p_mark, p_note), (1, 2), "偶数ページの傍注は、同じ見開きの奇数ページに置く");
    let body_left = l.pages[2]
        .all_items()
        .filter_map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) if r.size == Sp(10 * pt) => r.glyphs.iter().map(|g| g.x).min(),
            _ => None,
        })
        .min()
        .expect("本文がある");
    assert!(x_note < body_left, "本文の左に置く：{x_note:?} {body_left:?}");
    let (p_last, ..) = glyph_of(&l, "参");
    assert_eq!(glyph_of(&l, "乙").0, p_last, "最後のページには、偶数・奇数に関わらず置く");
}

/// 並列注（JLReq §4.2.7）：横組の傍注は、小口側の領域に、合印のある行の始まりに揃えて置き、本文の行長を
/// 領域と空きの分だけ短くする。余白に置くなら、本文の行長は変えない。縦組の頭注は版面の天、脚注は地に置く。
#[test]
fn parallel_notes() {
    use crate::display::DisplayItem;
    use crate::{Note, NoteKind, Pagination, ParallelArea, SidenoteSide};
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let note = |kind, t: &str| Inline {
        kind: InlineKind::Note(Note { kind, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let paged = |dir| PageMode::Paged {
        paper: crate::PaperSize { width: Sp(300 * pt), height: Sp(300 * pt) },
        lines_per_page: 10,
        head: Sp(20 * pt),
        gutter: Sp(20 * pt),
        pagination: Pagination::for_direction(dir),
        columns: crate::Columns::default(),
    };
    // 本文の字の、行の方向の位置の範囲（最初の字の始まりと最後の字の始まり）。
    let body_span = |l: &crate::Layout, yoko: bool| {
        let pos: Vec<Sp> = l.pages[0]
            .all_items()
            .filter_map(|i| match i {
                DisplayItem::Glyphs(r) if r.size == Sp(10 * pt) => {
                    Some(r.glyphs.iter().map(move |g| if yoko { g.x } else { g.y }))
                }
                _ => None,
            })
            .flatten()
            .collect();
        (*pos.iter().min().unwrap(), *pos.iter().max().unwrap())
    };

    // 横組：1 ページ目は右ページなので、小口は右。合印は 3 行目。
    let mut s = settings(f.clone(), Direction::Yoko, 20);
    s.page.mode = paged(Direction::Yoko);
    s.notes.parallel.chars = 5;
    let blocks = |s: &Settings| {
        let d = Document {
            counters: vec![],
            settings: s.clone(),
            blocks: vec![Block::Paragraph(para_of(vec![
                text(&"あ".repeat(45)),
                text("壱"),
                note(NoteKind::Sidenote, "甲乙"),
            ]))],
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&d, Mode::Preview { focus: None })
    };
    let l = blocks(&s);
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, x_mark, y_mark, ..) = glyph_of(&l, "壱");
    let (_, x_note, y_note, size_note, _) = glyph_of(&l, "甲");
    let (_, right) = body_span(&l, true);
    assert!(x_note > right, "本文の右に置く：{x_note:?} {right:?}");
    assert!(x_mark < Sp(20 * pt + 10 * 20 * pt), "{x_mark:?}");
    // 行の始まり（上端）を揃える：字の大きさの違いの分だけ、基準線がずれる。
    let top = |y: Sp, size: Sp| y - size.scale(crate::Scaled(65536 * 88 / 100));
    assert!((top(y_note, size_note) - top(y_mark, Sp(10 * pt))).0.abs() < 2 * pt, "{y_note:?} {y_mark:?}");
    // 版面の中：本文の行長は 200 − 5×8 − 20 = 140 pt。
    let (left, right) = body_span(&l, true);
    assert!(right - left < Sp(140 * pt), "{left:?} {right:?}");
    // 余白：本文の行長は 200 pt のまま、注は版面の外。右側に固定。
    s.notes.parallel.area = ParallelArea::Margin;
    s.notes.parallel.side = SidenoteSide::Right;
    let l = blocks(&s);
    let (left, right) = body_span(&l, true);
    assert!(right - left > Sp(180 * pt), "{left:?} {right:?}");
    assert!(glyph_of(&l, "甲").1 > Sp(20 * pt + 200 * pt), "版面の外");
    // 傍注の領域：版面の右の外、注の字はその中。
    let area = l.pages[0].region(crate::Region::Parallel(NoteKind::Sidenote)).expect("傍注の領域");
    let x = glyph_of(&l, "甲").1;
    assert!(area.x <= x && x < area.x + area.width && (area.width - Sp(5 * 8 * pt)).0.abs() < pt, "{area:?} {x:?}");

    // 縦組：頭注は天（本文の上）、脚注は地（本文の下）。
    let mut s = settings(f, Direction::Tate, 20);
    s.page.mode = paged(Direction::Tate);
    s.notes.parallel.chars = 5;
    let d = Document {
        counters: vec![],
        settings: s,
        blocks: vec![Block::Paragraph(para_of(vec![
            text("壱"),
            note(NoteKind::Headnote, "甲"),
            text("弐"),
            note(NoteKind::Footnote, "乙"),
        ]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&d, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (top_body, bottom_body) = body_span(&l, false);
    assert!(glyph_of(&l, "甲").2 < top_body, "頭注は本文の上");
    assert!(glyph_of(&l, "乙").2 > bottom_body, "脚注は本文の下");
    // 頭注・脚注の領域：注の字（の上端）はその中。
    for (kind, ch) in [(NoteKind::Headnote, "甲"), (NoteKind::Footnote, "乙")] {
        let area = l.pages[0].region(crate::Region::Parallel(kind)).expect("並列注の領域");
        let y = glyph_of(&l, ch).2;
        assert!(area.y <= y && y < area.y + area.height, "{kind:?} {area:?} {y:?}");
    }
}

/// 行間の合印が行頭より前へはみ出すなら、合印の先頭を行頭に揃える（JLReq §4.2.3）。
#[test]
fn interlinear_mark_at_line_start() {
    use crate::display::{DisplayItem, RunRole};
    use crate::{MarkPlacement, Note, NoteKind};
    let Some(f) = fonts() else { return };
    for dir in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), dir, 10);
        s.rules.indent = Length::Abs(Sp::ZERO);
        s.notes.endnote.mark = MarkPlacement::Interlinear;
        // 合印「（1）」はルビの大きさ（5 pt）で、該当項目「壱」（10 pt）より長く、行頭より前へ出る。
        s.notes.endnote.numbering.prefix = "（".into();
        s.notes.endnote.numbering.suffix = "）".into();
        // 該当項目に対する合印の位置（行の方向）。
        let offset = |before: &str| {
            let note = Inline {
                kind: InlineKind::Note(Note { kind: NoteKind::Endnote, body: vec![para_of(vec![text("注")])] }),
                source: SourceSpan::default(),
                style: Default::default(),
            };
            let d = Document {
                counters: vec![],
                settings: s.clone(),
                blocks: vec![Block::Paragraph(para_of(vec![text(before), text("壱"), note, text("弐")]))],
                script_lang: None,
                spans: Vec::new(),
            };
            let l = Engine::new().layout(&d, Mode::Preview { focus: None });
            let pick = |x: Sp, y: Sp| if dir == Direction::Yoko { x } else { y };
            let (_, x, y, ..) = glyph_of(&l, "壱");
            let mark = l.pages[0]
                .all_items()
                .filter_map(|i| match i {
                    DisplayItem::Glyphs(r) if r.role == RunRole::NoteMark => r.glyphs.first().map(|g| pick(g.x, g.y)),
                    _ => None,
                })
                .next()
                .expect("合印がある");
            mark - pick(x, y)
        };
        // 行頭に寄せたので、行の途中より後ろに置く。横組は合印の先頭が行頭（「壱」の始まり）に一致する。縦組は
        // 字がどれも全角で、ちょうど 5 pt ずれる。
        let shift = offset("") - offset("零");
        assert!(shift > Sp::ZERO, "{dir:?}：{shift:?}");
        match dir {
            Direction::Yoko => assert!(offset("").0.abs() < 65536 / 8, "{:?}", offset("")),
            Direction::Tate => assert!((shift - Sp(5 * 65536)).0.abs() < 65536 / 8, "{shift:?}"),
        }
    }
}

/// 欧文用の括弧（`(`・`)`）：内側の和字との間に和欧間の空きを入れず、行の調整でも延ばさない。外側には入れる。
/// `)` の前・`(` の後ろでは改行しない。
#[test]
fn western_brackets_with_japanese() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 40);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let doc = Document {
        counters: vec![],
        settings: s,
        blocks: vec![Block::Paragraph(para_of(vec![text("あ(い)う")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let x = |t: &str| glyph_of(&l, t).1;
    let size = glyph_of(&l, "い").3;
    // 「い」の直後に「)」：字の幅だけ離れる（空きなし）。
    assert_eq!(x(")") - x("い"), size);
    // 「(」と「い」の間も空きなし：「(」の送り幅だけ。外側の「あ」と「(」の間には和欧間（四分）がある。
    assert!(x("(") - x("あ") > size, "{:?}", x("(") - x("あ"));
}

/// 傍線・打ち消し線：傍線は横組で字の下、縦組で字の右、打ち消し線は字の中央を通す。続く要素の同じ線は一本に
/// つなぎ、波線は `Wave` にする。
#[test]
fn text_lines() {
    use crate::display::DisplayItem;
    use crate::{InlineStyle, LineStyle, Rect};
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for dir in [Direction::Yoko, Direction::Tate] {
        let styled = |t: &str, style: InlineStyle| Inline {
            kind: InlineKind::Text(t.into()),
            source: SourceSpan::default(),
            style,
        };
        let side = |l| InlineStyle { side_line: Some(l), ..Default::default() };
        let strike = InlineStyle { strike: Some(LineStyle::Solid), ..Default::default() };
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), dir, 20),
            blocks: vec![Block::Paragraph(para_of(vec![
                text("前"),
                styled("一二", side(LineStyle::Solid)),
                styled("三", side(LineStyle::Solid)),
                styled("波", side(LineStyle::Wavy)),
                styled("消", strike),
                styled("Ab", side(LineStyle::Solid)),
            ]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let items: Vec<&DisplayItem> = l.pages[0].all_items().collect();
        let rules: Vec<Rect> =
            items.iter().filter_map(|i| if let DisplayItem::Rule(r) = i { Some(r.rect) } else { None }).collect();
        let waves: Vec<crate::Wave> =
            items.iter().filter_map(|i| if let DisplayItem::Wave(w) = i { Some(*w) } else { None }).collect();
        assert_eq!((rules.len(), waves.len()), (3, 1), "{dir:?}: {rules:?}");
        // 傍線（一二三、Ab）、打ち消し線（消）の順。行の方向の長さ：一二三は 3 字、消は 1 字。
        let len = |r: &Rect| if dir == Direction::Yoko { r.width } else { r.height };
        assert_eq!(len(&rules[0]), Sp(30 * pt), "{dir:?}");
        let latin = rules[1];
        let rules = [rules[0], rules[2]];
        assert_eq!(len(&rules[1]), Sp(10 * pt), "{dir:?}");
        // 欧文の傍線は字の下：横組は下、縦組（回した欧文）は左。
        let (_, ax, ay, ..) = glyph_of(&l, "A");
        match dir {
            Direction::Yoko => assert!(latin.y > ay, "{latin:?} {ay:?}"),
            Direction::Tate => assert!(latin.x + latin.width < ax, "{latin:?} {ax:?}"),
        }
        // 位置：傍線は字の枠の外（横組は下、縦組は右）、打ち消し線は字の枠の中。
        let (_, gx, gy, size, _) = glyph_of(&l, "一");
        let (_, cx, cy, ..) = glyph_of(&l, "消");
        match dir {
            Direction::Yoko => {
                // 基準線（y）は字の枠の下端の少し上。傍線はそれより下、打ち消し線は字の枠の中。
                assert!(rules[0].y > gy, "{:?} {gy:?}", rules[0]);
                assert!(rules[1].y < cy && rules[1].y > cy - size, "{:?} {cy:?}", rules[1]);
            }
            Direction::Tate => {
                // 字の x は字の枠の中心。傍線は右（字の枠の右端 x + size/2 より右）。
                assert!(rules[0].x > gx + size.half(), "{:?} {gx:?}", rules[0]);
                assert!((rules[1].x - cx).0.abs() < size.half().0, "{:?} {cx:?}", rules[1]);
            }
        }
        // 波線の点は矩形の中。
        let w = waves[0];
        assert!(w.centerline().iter().all(|&(x, y)| x >= w.rect.x
            && x <= w.rect.x + w.rect.width
            && y >= w.rect.y
            && y <= w.rect.y + w.rect.height));
    }
}

/// 書体（[`crate::InlineStyle`]）：ファミリー・ウェイト・シェイプでフォントを引き、なければ近いものに替えて
/// 診断を返す。大きさは字の大きさを変え、位置は行送りの方向に動かす（行送りは変えない）。
#[test]
fn inline_styles() {
    use crate::display::DisplayItem;
    use crate::{FontShape, FontWeight, InlineStyle, Script, StyledFont};
    let Some(mut f) = fonts() else { return };
    let pt = 65536;
    // 欧文の「alt」ファミリーの太字として、和文のフォント（欧文の字形も持つ）を登録する。
    let alt = f.ja.clone();
    f.faces.push(StyledFont {
        family: "alt".into(),
        weight: FontWeight::BOLD,
        width: Default::default(),
        shape: FontShape::Upright,
        script: Script::Latin,
        font: alt.clone(),
    });
    let run_of = |l: &crate::Layout, t: &str| {
        l.pages[0]
            .all_items()
            .find_map(|i| match i {
                DisplayItem::Glyphs(r) if r.text.contains(t) => Some(r.clone()),
                _ => None,
            })
            .expect("字がある")
    };
    for dir in [Direction::Yoko, Direction::Tate] {
        let s = settings(f.clone(), dir, 20);
        let styled = |t: &str, style: InlineStyle| Inline {
            kind: InlineKind::Text(t.into()),
            source: SourceSpan::default(),
            style,
        };
        let layout = |inlines| {
            Engine::new().layout(
                &Document {
                    counters: vec![],
                    settings: s.clone(),
                    blocks: vec![Block::Paragraph(para_of(inlines))],
                    script_lang: None,
                    spans: Vec::new(),
                },
                Mode::Preview { focus: None },
            )
        };
        let bold = InlineStyle { family: "alt".into(), weight: FontWeight::BOLD, ..Default::default() };
        let l = layout(vec![text("あ"), styled("Ab", bold.clone()), text("Cd")]);
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        assert_eq!(run_of(&l, "Ab").font, alt.id());
        assert_ne!(run_of(&l, "Cd").font, alt.id());

        // ない書体は近いものに替える：ウェイト 400 を頼むと 700 しかない。ないファミリーは主のファミリー。
        let l = layout(vec![styled("Ab", InlineStyle { weight: FontWeight::REGULAR, ..bold.clone() })]);
        assert_eq!(run_of(&l, "Ab").font, alt.id());
        assert_eq!(l.diagnostics.len(), 1, "{:?}", l.diagnostics);
        let l = layout(vec![styled("Ab", InlineStyle { family: "none".into(), ..Default::default() })]);
        assert_ne!(run_of(&l, "Ab").font, alt.id());
        assert!(l.diagnostics.iter().all(|d| d.message.to_string().contains("ファミリー")), "{:?}", l.diagnostics);

        // 従属フォント：「sans」に欧文の書体がなければ、「alt」の欧文で組む（診断はない）。
        let mut linked = s.clone();
        linked.fonts.links.push(crate::FamilyLink { family: "sans".into(), script: Script::Latin, to: "alt".into() });
        let sans = InlineStyle { family: "sans".into(), weight: FontWeight::BOLD, ..Default::default() };
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: linked,
                blocks: vec![Block::Paragraph(para_of(vec![styled("Ab", sans.clone())]))],
                script_lang: None,
                spans: Vec::new(),
            },
            Mode::Preview { focus: None },
        );
        assert_eq!(run_of(&l, "Ab").font, alt.id());
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        // 従属の指定がなければ主のファミリー。
        let l = layout(vec![styled("Ab", sans)]);
        assert_ne!(run_of(&l, "Ab").font, alt.id());

        // 大きさと位置。
        let big = InlineStyle { size: Scaled(65536 * 3 / 2), ..Default::default() };
        let l = layout(vec![text("あ"), styled("い", big)]);
        assert_eq!(run_of(&l, "い").size, Sp(15 * pt));
        let up = InlineStyle { raise: Length::Abs(Sp(2 * pt)), ..Default::default() };
        let l = layout(vec![text("あ"), styled("い", up), text("う")]);
        // 同じ書体なので一つの並びになる：最初の字形が「あ」、次が「い」。
        let r = run_of(&l, "い");
        let (a, i) = (r.glyphs[0], r.glyphs[1]);
        let (da, di) = if dir == Direction::Yoko { (a.y, i.y) } else { (-a.x, -i.x) };
        assert_eq!(da - di, Sp(2 * pt), "{dir:?}");
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        // 隣の行に掛かるほど動かすと診断を返す（行送りは 17.5 pt）。
        let far = InlineStyle { raise: Length::Abs(Sp(20 * pt)), ..Default::default() };
        let l = layout(vec![styled("い", far)]);
        assert_eq!(l.diagnostics.len(), 1, "{:?}", l.diagnostics);

        // 同じエンジンで、書体だけを変えた段落を組み直す（中間表現の鍵に書体を含める）。
        let mut engine = Engine::new();
        let doc = |style: InlineStyle| Document {
            counters: vec![],
            settings: s.clone(),
            blocks: vec![Block::Paragraph(para_of(vec![styled("Ab", style)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = engine.layout(&doc(Default::default()), Mode::Preview { focus: None });
        assert_ne!(run_of(&l, "Ab").font, alt.id());
        let l = engine.layout(&doc(bold.clone()), Mode::Preview { focus: None });
        assert_eq!(run_of(&l, "Ab").font, alt.id());
    }
}

/// 重なりの順：本文の層を 0 とし、関係（上・下・`above`・`below`）を満たし、ほかは文書の順。矛盾は `plane` で。
#[test]
fn stack_depths() {
    use crate::stack::{Node, depths};
    use crate::{Layer, Plane};
    let layer = |plane, above: &[&str], below: &[&str]| Layer {
        plane,
        level: 0,
        above: above.iter().map(|s| s.to_string()).collect(),
        below: below.iter().map(|s| s.to_string()).collect(),
    };
    let (a, b, c) = (layer(Plane::Over, &[], &[]), layer(Plane::Over, &[], &["a"]), layer(Plane::Under, &[], &[]));
    let nodes =
        [Node { name: Some("a"), layer: &a }, Node { name: Some("b"), layer: &b }, Node { name: Some("c"), layer: &c }];
    // c は本文の下、b は本文の上で a の下。
    assert_eq!(depths(&nodes, |_| false), (vec![2, 1, -1], false));
    // 本文の層の名前（`fig`）より下と指定した Over は、矛盾。plane と文書の順で並べる。
    let d = layer(Plane::Over, &[], &["fig"]);
    let nodes = [Node { name: None, layer: &d }, Node { name: Some("c"), layer: &c }];
    assert_eq!(depths(&nodes, |n| n == "fig"), (vec![1, -1], true));
    // 下に重ねるもの同士の順は `above` で。知らない名前は無視する。
    let (e, f) = (layer(Plane::Under, &["f", "nobody"], &[]), layer(Plane::Under, &[], &[]));
    let nodes = [Node { name: Some("e"), layer: &e }, Node { name: Some("f"), layer: &f }];
    assert_eq!(depths(&nodes, |_| false), (vec![-1, -2], false));
}

/// ページの領域と、重ねて描くもの：文書の `Block::Overlay`（次のブロックのページの領域）と、飾りの
/// `Canvas::object`。描く順は深さの順。
#[test]
fn regions_and_overlays() {
    use crate::{
        Anchor, Canvas, DisplayItem, FolioMark, FolioPosition, Layer, Object, Overlay, PageInfo, Plane, Rect, Region,
    };
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 4,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination {
            folio_marks: vec![FolioMark::new(FolioPosition::CenterBottom)],
            ..crate::Pagination::for_direction(Direction::Yoko)
        },
        columns: crate::Columns::default(),
    };
    let obj = |key: &str, name: Option<&str>| Object {
        key: key.into(),
        alt: String::new(),
        name: name.map(Into::into),
        ..Object::default()
    };
    let overlay = |key, name, anchor, plane, below: &[&str]| {
        Block::Overlay(Overlay {
            object: obj(key, name),
            anchor,
            layer: Layer { plane, below: below.iter().map(|s| s.to_string()).collect(), ..Layer::default() },
            repeat: false,
            place: Default::default(),
        })
    };
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("一")])),
        Block::PageBreak(crate::PageBreak::Page),
        // 2 ページ目：紙の全面に下に、版面に上に（`top` より下）、もう一つ上に。
        overlay("bg", None, Anchor::Region(Region::Paper), Plane::Under, &[]),
        overlay("frame", None, Anchor::Region(Region::TextBlock), Plane::Over, &["top"]),
        overlay("top", Some("top"), Anchor::Region(Region::Column(0)), Plane::Over, &[]),
        Block::Paragraph(para_of(vec![text("二")])),
    ];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    // 飾り：ノンブルの枠に下に重ねる。紙の左上の隅を `corner` として公開する。
    let corner = Rect { x: Sp(0), y: Sp(0), width: Sp(5 * 65536), height: Sp(5 * 65536) };
    let deco = |page: &PageInfo<'_>, canvas: &mut Canvas<'_>| {
        if let Some(r) = page.region(Region::Folio(0)) {
            canvas.object(&obj("folio-bg", None), r, Layer { plane: Plane::Under, ..Layer::default() });
        }
        canvas.region("corner", corner);
    };
    let l = Engine::new().layout_with(&doc, Mode::Preview { focus: None }, &deco);
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let page = &l.pages[1];
    let b = page.region(Region::TextBlock).unwrap();
    assert_eq!(
        page.region(Region::Paper),
        Some(Rect { x: Sp(0), y: Sp(0), width: Sp(200 * 65536), height: Sp(300 * 65536) })
    );
    assert_eq!(page.region(Region::Column(0)).map(|c| (c.x, c.y, c.width)), Some((b.x, b.y, b.width)));
    // ノンブルの枠は版面の下。
    let folio = page.region(Region::Folio(0)).unwrap();
    assert!(folio.y > b.y + b.height);
    // 描く順：下に重ねるもの（文書のもの、飾りのもの）、本文と飾り、上に重ねるもの（frame の後に top）。
    let order: Vec<String> = page
        .all_items()
        .map(|i| match i {
            DisplayItem::Object(o) => format!("{}@{}", o.key, o.depth),
            DisplayItem::Glyphs(r) => r.text.trim_start().to_string(),
            _ => "rule".into(),
        })
        .collect();
    assert_eq!(order, ["bg@-2", "folio-bg@-1", "二", "2", "frame@1", "top@2"], "{order:?}");
    // 1 ページ目には文書の重ねるものはない（飾りのものだけ）。
    assert_eq!(l.pages[0].all_items().filter(|i| matches!(i, DisplayItem::Object(_))).count(), 1);
    assert_eq!(l.pages[0].region(Region::Named("corner".into())), Some(corner));

    // オブジェクトの名前でなければ、飾りが公開した領域に重ねる。
    let blocks = vec![
        overlay("mark", None, Anchor::Object("corner".into()), Plane::Over, &[]),
        Block::Paragraph(para_of(vec![text("一")])),
    ];
    let doc = Document { counters: vec![], settings: doc.settings, blocks, script_lang: None, spans: Vec::new() };
    let l = Engine::new().layout_with(&doc, Mode::Preview { focus: None }, &deco);
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let mark = l.pages[0].all_items().find_map(|i| match i {
        DisplayItem::Object(o) if o.key == "mark" => Some(o.rect),
        _ => None,
    });
    assert_eq!(mark, Some(corner));
}

/// ブロックの外部オブジェクト：行取りの行数を占め、行長の中で揃える。名前の付いた箱に重ねて描ける。扉の中にも
/// 置け、扉のページの紙の全面に重ねられる。
#[test]
fn block_objects() {
    use crate::{
        Align, Anchor, BlockObject, DisplayItem, Layer, Length, Object, Overlay, PlacedObject, Region, TitleItem,
        TitlePage, TitlePageKind,
    };
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let em = Sp(10 * 65536);
    let pitch = Sp(em.0 * 7 / 4);
    let obj =
        |key: &str, name: Option<&str>| Object { key: key.into(), name: name.map(Into::into), ..Object::default() };
    let figure = Block::Object(BlockObject {
        caption: None,
        object: obj("fig.png", Some("fig")),
        lines: crate::BlockLines::Lines(2),
        length: Some(Length::Zw(Scaled(3 * 65536))),
        align: Align::Center,
        float: None,
    });
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("前")])),
        figure,
        Block::Overlay(Overlay {
            object: obj("mark", None),
            anchor: Anchor::Object("fig".into()),
            layer: Layer::default(),
            repeat: false,
            place: Default::default(),
        }),
        Block::Paragraph(para_of(vec![text("後")])),
        Block::TitlePage(TitlePage {
            content: vec![
                TitleItem::Overlay(Overlay {
                    object: obj("cover", None),
                    anchor: Anchor::Region(Region::Paper),
                    layer: Layer { plane: crate::Plane::Under, ..Layer::default() },
                    repeat: false,
                    place: Default::default(),
                }),
                TitleItem::Object(BlockObject {
                    caption: None,
                    object: obj("logo", None),
                    lines: crate::BlockLines::Lines(3),
                    length: None,
                    align: Align::Start,
                    float: None,
                }),
            ],
            kind: TitlePageKind::Half,
            folio: false,
        }),
    ];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let objects = |p: usize| -> Vec<PlacedObject> {
        l.pages[p]
            .all_items()
            .filter_map(|i| match i {
                DisplayItem::Object(o) => Some(o.clone()),
                _ => None,
            })
            .collect()
    };
    let b = l.pages[0].region(Region::TextBlock).unwrap();
    let page0 = objects(0);
    let fig = &page0[0];
    // 2 行目と 3 行目の行取り。行長 10 字の中央に 3 字。
    assert_eq!(fig.key, "fig.png");
    assert_eq!((fig.rect.y, fig.rect.height), (b.y + pitch, pitch + em));
    assert_eq!((fig.rect.x, fig.rect.width), (b.x + Sp(em.0 * 7 / 2), Sp(em.0 * 3)));
    // 名前の付いた箱に重ねたものは、同じ矩形で本文の上。
    assert_eq!((page0[1].key.as_str(), page0[1].rect, page0[1].depth), ("mark", fig.rect, 1));
    // 後 は 4 行目。
    assert_eq!(glyph_of(&l, "後").2 - glyph_of(&l, "前").2, Sp(pitch.0 * 3));
    // 扉は改丁で 3 ページ目：紙の全面に下に重ね、図版（3 行）は 8 行の中央（3〜5 行目）。
    let title = objects(2);
    assert_eq!(title.iter().map(|o| (o.key.as_str(), o.depth)).collect::<Vec<_>>(), [("cover", -1), ("logo", 0)]);
    assert_eq!(title[0].rect, l.pages[2].region(Region::Paper).unwrap());
    assert_eq!(title[1].rect.y, b.y + Sp(pitch.0 * 2));
}

/// 分割禁止のまとまり：今のページに入らなければ次のページから置く（プレビュー・コンパイルとも）。段より長い
/// まとまりは分けて置き、診断を返す。
#[test]
fn keep_groups() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let para = |t: String| Block::Paragraph(para_of(vec![text(&t)]));
    // 6 行の段落の後ろに 3 行の段落（「終」で終わる）：まとめなければ 2 行がページに残る。
    let blocks = |keep: bool, rest: usize| {
        let mut v = vec![para("あ".repeat(60))];
        if keep {
            v.push(Block::KeepStart);
        }
        v.push(para(format!("{}終", "い".repeat(rest))));
        if keep {
            v.push(Block::KeepEnd);
        }
        v
    };
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let layout = |keep, rest| {
            Engine::new().layout(
                &Document {
                    counters: vec![],
                    settings: s.clone(),
                    blocks: blocks(keep, rest),
                    script_lang: None,
                    spans: Vec::new(),
                },
                mode,
            )
        };
        let l = layout(false, 29);
        assert_eq!(glyph_of(&l, "い").0, 0, "{mode:?}");
        let l = layout(true, 29);
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        assert_eq!((glyph_of(&l, "い").0, glyph_of(&l, "終").0), (1, 1), "{mode:?}");
        // 9 行のまとまりは 8 行の段に入らない：分けて置く。
        let l = layout(true, 89);
        assert_eq!(glyph_of(&l, "い").0, 0, "{mode:?}");
        assert!(l.diagnostics.iter().any(|d| d.message.to_string().contains("分割禁止")), "{:?}", l.diagnostics);
    }
}

/// 見開きの浮動体：参照の位置より後ろの最初の見開き（偶数ページから二枚）の、二ページの版面にわたる矩形の中央に
/// 置き、両方のページに描いてそれぞれの紙の中だけを描く。参照の位置が偶数ページなら、次の奇数ページは本文を続ける。
#[test]
fn spread_floats() {
    use crate::{Align, BlockObject, DisplayItem, Float, FloatArea};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    let paper = crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) };
    s.page.mode = PageMode::Paged {
        paper,
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = Block::Object(BlockObject {
        caption: None,
        object: crate::Object { key: "s.png".into(), ..Default::default() },
        lines: crate::BlockLines::Lines(4),
        length: None,
        align: Align::Center,
        float: Some(Float { area: FloatArea::Spread, ..Float::default() }),
    });
    let para = |t: String| Block::Paragraph(para_of(vec![text(&t)]));
    // 後ろの本文は 16 行（参照のページに 7 行、次の本文のページに 8 行、その次に 1 行）。
    // 参照が 1 ページ目（奇数）：見開きは 2・3 ページ、本文は 4・5 ページ。
    // 参照が 2 ページ目（偶数）：3 ページは本文、見開きは 4・5 ページ、本文の残りは 6 ページ。
    for (before, pages, last) in [(1, [1, 2], 4), (9, [3, 4], 5)] {
        let blocks =
            vec![para("あ".repeat(10 * before)), figure.clone(), para(format!("{}終", "い".repeat(10 * 15 + 5)))];
        for mode in [Mode::Preview { focus: None }, Mode::Compile] {
            let l = Engine::new().layout(
                &Document {
                    counters: vec![],
                    settings: s.clone(),
                    blocks: blocks.clone(),
                    script_lang: None,
                    spans: Vec::new(),
                },
                mode,
            );
            assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
            let objs: Vec<(usize, crate::PlacedObject)> = l
                .pages
                .iter()
                .enumerate()
                .flat_map(|(n, p)| {
                    p.all_items().filter_map(move |i| match i {
                        DisplayItem::Object(o) => Some((n, o.clone())),
                        _ => None,
                    })
                })
                .collect();
            assert_eq!(objs.iter().map(|o| o.0).collect::<Vec<_>>(), pages, "{mode:?}");
            let (a, b) = (&objs[0].1, &objs[1].1);
            // 左のページ（偶数）の座標で、二ページの版面（各 100pt、ノド 10pt ずつ）にわたる。
            let block_w = l.pages[pages[0]].region(crate::Region::TextBlock).unwrap().width;
            assert_eq!(a.rect.width, paper.width + Sp(10 * 65536) + block_w - (paper.width - Sp(10 * 65536) - block_w));
            assert_eq!(b.rect.x, a.rect.x - paper.width);
            assert_eq!(a.clip.map(|c| c.width), Some(paper.width));
            assert_eq!(glyph_of(&l, "終").0, last, "{mode:?}");
        }
    }
}

/// 浮動体の窓：置き待ちの天地の浮動体が、置いてよい最後の見開きまで来たら、本文より先に置く（本文は浮動体の後ろへ
/// 送る）。窓が広ければ、本文と交互に置く。
#[test]
fn float_window() {
    use crate::{Align, BlockObject, DisplayItem, Float};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = |key: &str, window| {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: key.into(), ..Default::default() },
            lines: crate::BlockLines::Lines(7),
            length: None,
            align: Align::Center,
            float: Some(Float { window, ..Float::default() }),
        })
    };
    let pages_of = |l: &crate::Layout, t: &str| -> Vec<usize> {
        let has = |p: &crate::Page| {
            p.all_items().any(
                |i| matches!(i, DisplayItem::Glyphs(r) if (0..r.glyphs.len()).any(|k| r.glyph_text(k).contains(t))),
            )
        };
        l.pages.iter().enumerate().filter(|(_, p)| has(p)).map(|(n, _)| n).collect()
    };
    // 1 ページ目の 1 行目の後ろに、7 行の図を三つ（どれも 1 ページ目には入らない）。2 ページ目から一つずつ天に置く。
    for (window, body) in [(9, vec![0, 1, 2, 3]), (1, vec![0, 3, 4])] {
        let blocks = vec![
            Block::Paragraph(para_of(vec![text("前")])),
            figure("a.png", window),
            figure("b.png", window),
            figure("c.png", window),
            Block::Paragraph(para_of(vec![text(&"い".repeat(10 * 9))])),
        ];
        let l = Engine::new().layout(
            &Document { counters: vec![], settings: s.clone(), blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        );
        assert_eq!(pages_of(&l, "い"), body, "window {window}");
    }
}

/// 長さで指定したブロックの外部オブジェクト：収まる最小の行数の行取りに切り上げ、行取りの中央に置く。
#[test]
fn block_object_by_length() {
    use crate::{Align, BlockLines, BlockObject, DisplayItem, Length, Object};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let (em, pitch) = (Sp(10 * 65536), Sp(10 * 65536 * 7 / 4));
    // 30pt：1 行取りは 10pt、2 行取りは 27.5pt、3 行取りは 45pt なので 3 行取り。
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("前")])),
        Block::Object(BlockObject {
            caption: None,
            object: Object { key: "fig.png".into(), ..Object::default() },
            lines: BlockLines::Length(Length::Zw(Scaled(3 * 65536))),
            length: None,
            align: Align::Center,
            float: None,
        }),
        Block::Paragraph(para_of(vec![text("後")])),
    ];
    // 行送りが 0 でも panic しない。
    let mut zero = s.clone();
    zero.page.line_spacing = LineSpacing::Pitch(Length::Abs(Sp::ZERO));
    let _ = Engine::new().layout(
        &Document { counters: vec![], settings: zero, blocks: blocks.clone(), script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    let fig = l.pages[0]
        .all_items()
        .find_map(|i| match i {
            DisplayItem::Object(o) => Some(o.clone()),
            _ => None,
        })
        .expect("図版");
    let top = l.pages[0].region(crate::Region::TextBlock).unwrap().y + pitch;
    assert_eq!(fig.rect.height, Sp(em.0 * 3));
    assert_eq!(fig.rect.y, top + (Sp(pitch.0 * 2) + em - Sp(em.0 * 3)).half());
    // 後 は 5 行目。
    assert_eq!(glyph_of(&l, "後").2 - glyph_of(&l, "前").2, Sp(pitch.0 * 4));
}

/// インラインの外部オブジェクト：行の方向に指定の長さ、行送り方向に 2 行分。置いた行の行送りを広げ、箱の後ろの
/// 端を字の行の枠の後ろの端に揃える。
#[test]
fn inline_objects_expand_the_line() {
    use crate::{DisplayItem, InlineObject, Length, Object, ObjectWrap, Region};
    let Some(f) = fonts() else { return };
    let em = Sp(10 * 65536);
    let pitch = Sp(em.0 * 7 / 4);
    for direction in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), direction, 10);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
            lines_per_page: 8,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: crate::Pagination::for_direction(direction),
            columns: crate::Columns::default(),
        };
        let object = inline(InlineKind::Object(InlineObject {
            object: Object { key: "eq".into(), ..Object::default() },
            length: Length::Zw(Scaled(2 * 65536)),
            lines: 2,
            wrap: ObjectWrap::Expand,
            descent: None,
        }));
        let blocks = vec![
            Block::Paragraph(para_of(vec![text("一")])),
            Block::Paragraph(para_of(vec![text("あ"), object, text("い")])),
            Block::Paragraph(para_of(vec![text("後")])),
        ];
        let l = Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        );
        let b = l.pages[0].region(Region::TextBlock).unwrap();
        let o = l.pages[0]
            .all_items()
            .find_map(|i| match i {
                DisplayItem::Object(o) => Some(o.clone()),
                _ => None,
            })
            .expect("外部オブジェクト");
        // 行送り方向の位置（横組は y、縦組は右からの距離）と行の方向の位置。
        let block = |g: (usize, Sp, Sp, Sp, crate::Rotation)| match direction {
            Direction::Yoko => (g.2, g.1),
            Direction::Tate => (b.x + b.width - g.1, g.2),
        };
        let (one, a, after) = (block(glyph_of(&l, "一")), block(glyph_of(&l, "あ")), block(glyph_of(&l, "後")));
        // あ の行は 2・3 行目の行取りで、字は 3 行目。後 は 4 行目。
        assert_eq!((a.0 - one.0, after.0 - one.0), (Sp(pitch.0 * 2), Sp(pitch.0 * 3)), "{direction:?}");
        // 箱：2・3 行目（行送り方向に 1 行送り + 1 字）、あ の後ろ（字下げ 1 字 + あ）から 2 字。
        let (len, ext) = (Sp(em.0 * 2), pitch + em);
        match direction {
            Direction::Yoko => {
                assert_eq!((o.rect.y, o.rect.height, o.rect.width), (b.y + pitch, ext, len));
                assert_eq!(o.rect.x, b.x + em + em);
            }
            Direction::Tate => {
                assert_eq!((o.rect.x + o.rect.width, o.rect.width, o.rect.height), (b.x + b.width - pitch, ext, len));
                assert_eq!(o.rect.y, b.y + em + em);
            }
        }
    }
}

/// 基準線に置くインラインの外部オブジェクト（`descent`）：箱の後ろの端を基準線から深さだけ後ろに置く。横組の
/// 基準線は和文の字の基準線、縦組は行の中心線。大きさは `descent` のないものと同じ。中身の種類はそのまま渡す。
#[test]
fn inline_object_descent() {
    use crate::{DisplayItem, InlineObject, Length, Object, ObjectWrap};
    let Some(f) = fonts() else { return };
    let em = Sp(10 * 65536);
    let depth = Sp(2 * 65536);
    for direction in [Direction::Yoko, Direction::Tate] {
        let object = |key: &str, descent: Option<Length>| {
            inline(InlineKind::Object(InlineObject {
                object: Object { key: key.into(), media: Some("application/mathml+xml".into()), ..Object::default() },
                length: Length::Zw(Scaled(65536)),
                lines: 1,
                wrap: ObjectWrap::Expand,
                descent,
            }))
        };
        let inlines = vec![text("あ"), object("plain", None), object("math", Some(Length::Abs(depth))), text("い")];
        let doc = Document {
            settings: settings(f.clone(), direction, 20),
            counters: vec![],
            blocks: vec![Block::Paragraph(para_of(inlines))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let rect = |key: &str| {
            l.pages[0]
                .all_items()
                .find_map(|i| match i {
                    DisplayItem::Object(o) if o.key == key => Some(o.clone()),
                    _ => None,
                })
                .expect("外部オブジェクト")
        };
        let (plain, math) = (rect("plain"), rect("math"));
        assert_eq!(math.media.as_deref(), Some("application/mathml+xml"));
        assert_eq!((math.rect.width, math.rect.height), (plain.rect.width, plain.rect.height), "{direction:?}");
        match direction {
            Direction::Yoko => {
                // 字形の y は基準線。
                let (_, _, baseline, ..) = glyph_of(&l, "あ");
                assert_eq!(math.rect.y + math.rect.height, baseline + depth);
                assert_eq!(plain.rect.height, em);
            }
            Direction::Tate => {
                // 字の枠の後ろの端（左）は中心線から半字、基準線に置くものは中心線から深さ。
                assert_eq!(math.rect.x - plain.rect.x, Sp(em.0 / 2) - depth);
            }
        }
    }
}

/// 任意の改行位置の `pre` の外部オブジェクト：そこで改行した行の末尾に置き、`lines` で行送りを広げる。改行
/// しなければ置かない。
#[test]
fn discretionary_object() {
    use crate::{DiscPart, DisplayItem, InlineObject, Length, Object, ObjectWrap, Region};
    let Some(f) = fonts() else { return };
    let em = Sp(10 * 65536);
    let layout = |chars: u32, pre: Vec<DiscPart>| {
        let mut s = settings(f.clone(), Direction::Yoko, chars);
        s.rules.indent = Length::Abs(Sp::ZERO);
        let inlines = vec![
            text("あいうえ"),
            inline(InlineKind::Discretionary { pre, post: Vec::new(), nobreak: "お".into(), penalty: None }),
            text("かきく"),
        ];
        let doc = Document {
            settings: s,
            counters: vec![],
            blocks: vec![Block::Paragraph(para_of(inlines))],
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&doc, Mode::Preview { focus: None })
    };
    let op = || {
        vec![DiscPart::Object(InlineObject {
            object: Object { key: "op".into(), ..Object::default() },
            length: Length::Zw(Scaled(65536)),
            lines: 2,
            wrap: ObjectWrap::Expand,
            descent: None,
        })]
    };
    let objects = |l: &crate::Layout| {
        l.pages[0]
            .all_items()
            .filter_map(|i| match i {
                DisplayItem::Object(o) => Some(o.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // 改行しなければ置かない。
    assert!(objects(&layout(20, op())).is_empty());
    // 5 字で改行：行末の「お」の位置に箱を置く。
    let broken = layout(5, op());
    let b = broken.pages[0].region(Region::TextBlock).unwrap();
    let [rect] = objects(&broken)[..] else { panic!("箱が一つ") };
    assert_eq!((rect.x, rect.width), (b.x + Sp(em.0 * 4), em));
    // 箱の行は 2 行取り：文字列の `pre` のときより、字が 1 行送り後ろに下がる。
    let text_pre = layout(5, DiscPart::from_text("お"));
    let y = |l: &crate::Layout, t: &str| glyph_of(l, t).2;
    let pitch = Sp(em.0 * 7 / 4);
    assert_eq!(y(&broken, "あ") - y(&text_pre, "あ"), pitch);
    assert_eq!(y(&broken, "か") - y(&text_pre, "か"), pitch);
}

/// 本文を回り込ませるインラインの外部オブジェクト：段落の先頭に置き、2 行目からの行を箱の分だけ下げる。
/// 箱の行はページで分けない。
#[test]
fn inline_objects_run_around() {
    use crate::{DisplayItem, InlineObject, Length, Object, ObjectWrap, Region};
    let Some(f) = fonts() else { return };
    let em = Sp(10 * 65536);
    let pitch = Sp(em.0 * 7 / 4);
    let body = "一二三四五六七八九十百千万甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午";
    let ch = |k: usize| body.chars().nth(k).unwrap().to_string();
    for direction in [Direction::Yoko, Direction::Tate] {
        for before in [0usize, 6] {
            let mut s = settings(f.clone(), direction, 10);
            s.page.mode = PageMode::Paged {
                paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
                lines_per_page: 8,
                head: Sp(10 * 65536),
                gutter: Sp(10 * 65536),
                pagination: crate::Pagination::for_direction(direction),
                columns: crate::Columns::default(),
            };
            let object = inline(InlineKind::Object(InlineObject {
                object: Object { key: "fig".into(), ..Object::default() },
                length: Length::Zw(Scaled(2 * 65536)),
                lines: 3,
                wrap: ObjectWrap::RunAround,
                descent: None,
            }));
            let mut blocks: Vec<Block> = (0..before).map(|_| Block::Paragraph(para_of(vec![text("前")]))).collect();
            blocks.push(Block::Paragraph(para_of(vec![object, text(body)])));
            let l = Engine::new().layout(
                &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
                Mode::Preview { focus: None },
            );
            let (page, o) = l
                .pages
                .iter()
                .enumerate()
                .find_map(|(n, p)| {
                    p.all_items().find_map(|i| match i {
                        DisplayItem::Object(o) => Some((n, o.clone())),
                        _ => None,
                    })
                })
                .expect("外部オブジェクト");
            // 前に 6 行あれば、箱の 3 行は残りの 2 行に入らないので次のページへ。
            assert_eq!(page, if before == 0 { 0 } else { 1 }, "{direction:?}");
            let b = l.pages[page].region(Region::TextBlock).unwrap();
            // （ページ、行送り方向の位置、行の方向の位置）。
            let at = |k: usize| {
                let g = glyph_of(&l, &ch(k));
                match direction {
                    Direction::Yoko => (g.0, g.2 - b.y, g.1 - b.x),
                    Direction::Tate => (g.0, b.x + b.width - g.1, g.2 - b.y),
                }
            };
            // 行の頭の字：1 行目は字下げ 1 字と箱 2 字の後ろ、2・3 行目は 3 字下げ、4 行目は下げない。
            let heads: Vec<_> = [0, 7, 14, 21].iter().map(|&k| at(k)).collect();
            let (first, flush) = (heads[0].1, heads[3].2);
            for (j, h) in heads.iter().enumerate() {
                let inline = if j < 3 { Sp(em.0 * 3) } else { Sp::ZERO };
                assert_eq!(
                    (h.0, h.1 - first, h.2 - flush),
                    (page, Sp(pitch.0 * j as i64), inline),
                    "{direction:?} 行 {j}"
                );
            }
            // 箱：1〜3 行目（行送り方向に 2 行送り + 1 字）、字下げの後ろから 2 字。
            let (len, ext) = (Sp(em.0 * 2), Sp(pitch.0 * 2) + em);
            let top = Sp::ZERO;
            match direction {
                Direction::Yoko => {
                    assert_eq!((o.rect.y - b.y, o.rect.height, o.rect.width), (top, ext, len));
                    assert_eq!(o.rect.x, b.x + em);
                }
                Direction::Tate => {
                    assert_eq!(
                        (b.x + b.width - (o.rect.x + o.rect.width), o.rect.width, o.rect.height),
                        (top, ext, len)
                    );
                    assert_eq!(o.rect.y, b.y + em);
                }
            }
        }
    }
}

/// 後ろの全ページに描く重ねて描くもの：同じ名前の次のものか `Block::OverlayEnd` のページの前まで。`level` は
/// 同じ `plane` の中の高さ。
#[test]
fn repeating_overlays_and_levels() {
    use crate::{Anchor, DisplayItem, Layer, Object, Overlay, Region};
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 1,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let overlay = |key: &str, name: Option<&str>, level: i32, repeat: bool| {
        Block::Overlay(Overlay {
            object: Object { key: key.into(), name: name.map(Into::into), ..Object::default() },
            anchor: Anchor::Region(Region::TextBlock),
            layer: Layer { level, ..Layer::default() },
            repeat,
            place: Default::default(),
        })
    };
    let p = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    let blocks = vec![
        overlay("h1", Some("h"), 0, true),
        overlay("top", None, 5, false),
        overlay("low", None, -5, false),
        p("一"),
        p("二"),
        overlay("h2", Some("h"), 0, true),
        overlay("x", Some("x"), 0, true),
        p("三"),
        Block::OverlayEnd("h".into()),
        p("四"),
        p("五"),
    ];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    let keys: Vec<Vec<String>> = l
        .pages
        .iter()
        .map(|p| {
            p.all_items()
                .filter_map(|i| match i {
                    DisplayItem::Object(o) => Some(o.key.clone()),
                    _ => None,
                })
                .collect()
        })
        .collect();
    let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(keys, vec![v(&["low", "h1", "top"]), v(&["h1"]), v(&["h2", "x"]), v(&["x"]), v(&["x"])]);
}

/// 重ねて描くものの位置：領域の辺から決める。指定しない辺は基準の矩形の辺。
#[test]
fn overlay_placement_from_regions() {
    use crate::{Anchor, DisplayItem, Edge, Object, Overlay, Placement, Region, Side};
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 4,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let edge = |region, side, pt: i64| Some(Edge { region, side, offset: Length::Abs(Sp(pt * 65536)) });
    let place = |place| {
        Block::Overlay(Overlay {
            object: Object { key: "o".into(), ..Object::default() },
            anchor: Anchor::Region(Region::Paper),
            place,
            ..Overlay::default()
        })
    };
    let blocks = vec![
        // 版面の右の 3pt 外から幅 20pt、紙の上の 5pt 下から版面の上まで。
        place(Placement {
            left: edge(Region::TextBlock, Side::Right, 3),
            width: Some(Length::Abs(Sp(20 * 65536))),
            top: edge(Region::Paper, Side::Top, 5),
            bottom: edge(Region::TextBlock, Side::Top, 0),
            ..Placement::default()
        }),
        // 右の辺と高さだけ：左は紙の左、上は紙の上。
        place(Placement {
            right: edge(Region::TextBlock, Side::Center, 0),
            height: Some(Length::Abs(Sp(7 * 65536))),
            ..Placement::default()
        }),
        // ページにない領域。
        place(Placement { left: edge(Region::Column(3), Side::Left, 0), ..Placement::default() }),
        Block::Paragraph(para_of(vec![text("一")])),
    ];
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    let page = &l.pages[0];
    let b = page.region(Region::TextBlock).unwrap();
    let rects: Vec<crate::Rect> = page
        .all_items()
        .filter_map(|i| match i {
            DisplayItem::Object(o) => Some(o.rect),
            _ => None,
        })
        .collect();
    let pt = |n: i64| Sp(n * 65536);
    assert_eq!(rects.len(), 2);
    assert_eq!(
        (rects[0].x, rects[0].width, rects[0].y, rects[0].height),
        (b.x + b.width + pt(3), pt(20), pt(5), b.y - pt(5))
    );
    assert_eq!(
        (rects[1].x, rects[1].width, rects[1].y, rects[1].height),
        (Sp::ZERO, b.x + b.width.half(), Sp::ZERO, pt(7))
    );
    assert!(l.diagnostics.iter().any(|d| d.message.to_string().contains("Column(3)")));
}

/// 差分：番号ごとに `Page::fingerprint` で比べる。最後のページだけを変えれば、最後のページだけが変わる。
#[test]
fn layout_diff() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 1,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let doc = |last: &str, n: usize| Document {
        counters: vec![],
        settings: s.clone(),
        blocks: ["一", "二", last, "四"][..n].iter().map(|t| Block::Paragraph(para_of(vec![text(t)]))).collect(),
        script_lang: None,
        spans: Vec::new(),
    };
    let mut e = Engine::new();
    let a = e.layout(&doc("三", 4), Mode::Preview { focus: None });
    let b = e.layout(&doc("参", 4), Mode::Preview { focus: None });
    assert_eq!(b.diff(&b), crate::LayoutDiff { page_count: 4, ..Default::default() });
    let d = b.diff(&a);
    assert_eq!((d.page_count, d.changed, d.new_fonts.len(), d.diagnostics_changed), (4, vec![2], 0, false));
    // 前の結果がなければ（空なら）、全ページとフォントが新しい。ページが減れば `page_count` で分かる。
    let empty = crate::Layout {
        pages: vec![],
        fonts: vec![],
        diagnostics: vec![],
        anchors: vec![],
        colors: vec![],
        specials: Vec::new(),
    };
    let d = a.diff(&empty);
    assert_eq!((d.changed, d.new_fonts.len()), (vec![0, 1, 2, 3], a.fonts.len()));
    let c = e.layout(&doc("三", 2), Mode::Preview { focus: None });
    assert_eq!(c.diff(&a), crate::LayoutDiff { page_count: 2, ..Default::default() });
}

/// `serde` feature：ページと差分を JSON にできる。フォントの識別子は 16 進の文字列。
#[cfg(any(feature = "serde", feature = "cache"))]
#[test]
fn serialize_pages() {
    let Some(f) = fonts() else { return };
    let s = settings(f.clone(), Direction::Yoko, 9);
    let l = Engine::new().layout(
        &Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(para_of(vec![text("一")]))],
            script_lang: None,
            spans: Vec::new(),
        },
        Mode::Preview { focus: None },
    );
    let page = serde_json::to_value(&l.pages[0]).unwrap();
    assert!(page["items"].as_array().is_some_and(|i| !i.is_empty()));
    let diff = serde_json::to_value(l.diff(&crate::Layout {
        pages: vec![],
        fonts: vec![],
        diagnostics: vec![],
        anchors: vec![],
        colors: vec![],
        specials: Vec::new(),
    }))
    .unwrap();
    assert!(diff["new_fonts"][0].as_str().is_some_and(|s| s.len() == 32));
}

/// エンジンは組版スレッドに移せる。キャッシュを捨てても、別のフォントの文書を挟んでも、結果は同じ。
#[test]
fn engine_caches_do_not_change_results() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<Engine>();
    let Some(f) = fonts() else { return };
    let doc = |f: FontSet| Document {
        counters: vec![],
        settings: settings(f, Direction::Yoko, 9),
        blocks: vec![Block::Paragraph(para_of(vec![text("一二三")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let mut e = Engine::new();
    let a = e.layout(&doc(f.clone()), Mode::Preview { focus: None });
    // 和文のフォントを欧文のものに替えた文書を挟む（前のフォントは捨てられる）。
    let other = FontSet::new(f.latin.clone(), f.latin.clone());
    let _ = e.layout(&doc(other), Mode::Preview { focus: None });
    assert_eq!(e.layout(&doc(f.clone()), Mode::Preview { focus: None }).pages, a.pages);
    e.clear_caches();
    assert_eq!(e.layout(&doc(f), Mode::Preview { focus: None }).pages, a.pages);
}

fn tx(s: &str) -> Vec<crate::doc::TcyPart> {
    vec![crate::doc::TcyPart::Text(s.into())]
}

/// 振分け（JLReq §3.7.2）：項目の数と行の数は別。全体が収まる行数に行送りを広げ、本文の行はその中央。括弧は
/// 全体の長さに伸ばす。`lines` を指定すれば、その行数（収まらなくても増やさない）。
#[test]
fn furiwake() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let layout = |lines: Option<u32>| {
            let fw = crate::Furiwake {
                // 3 行（10 pt の半分の 5 pt）：15 pt。
                items: vec![vec![tx("甲乙")], vec![tx("丙"), tx("丁")]],
                lines,
                brackets: [
                    Some(crate::Bracket { kind: crate::BracketKind::Char('｛'), width: Scaled(65536 / 2) }),
                    Some(crate::Bracket { kind: crate::BracketKind::Char('｝'), width: Scaled(65536 / 2) }),
                ],
                ..Default::default()
            };
            let doc = Document {
                counters: vec![],
                settings: settings(f.clone(), direction, 20),
                blocks: vec![
                    Block::Paragraph(para_of(vec![text("前")])),
                    Block::Paragraph(para_of(vec![text("本"), inline(InlineKind::Furiwake(fw)), text("後")])),
                    Block::Paragraph(para_of(vec![text("次")])),
                ],
                script_lang: None,
                spans: Vec::new(),
            };
            Engine::new().layout(&doc, Mode::Preview { focus: None })
        };
        // (字詰め方向, 行送り方向)。縦組は行送りを左向きを正にする。
        let pos = |l: &crate::Layout, t: &str| {
            let g = glyph_of(l, t);
            if direction == Direction::Yoko { (g.1, g.2) } else { (g.2, Sp(-g.1.0)) }
        };
        let near = |a: Sp, b: f64| (a.0 as f64 / pt as f64 - b).abs() < 1.0;
        let l = layout(None);
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let (mae, hon, tsugi) = (pos(&l, "前"), pos(&l, "本"), pos(&l, "次"));
        let (ko, hei, tei) = (pos(&l, "甲"), pos(&l, "丙"), pos(&l, "丁"));
        // 15 pt は 1 行（10 pt）に収まらず 2 行取り（10 + 17.5 = 27.5 pt）。本文の行はその中央。
        assert!(near(hon.1 - mae.1, 17.5 / 2.0 + 17.5 - 5.0 + 5.0), "{direction:?}: {mae:?} {hon:?}");
        assert!(near(tsugi.1 - mae.1, 3.0 * 17.5), "{direction:?}: {tsugi:?}");
        // 行は 5 pt ずつ、中央の行（丙）が本文の行と同じ位置。
        assert_eq!((hei.1 - ko.1, tei.1 - hei.1), (Sp(5 * pt), Sp(5 * pt)), "{direction:?}");
        // （字の位置は基準線か字の枠の端なので、字の大きさの違う分だけずれる）。
        assert!((hei.1 - hon.1).0.abs() < 3 * pt, "{direction:?}: {hei:?} {hon:?}");
        // 行頭は前の括弧（幅 5 pt）の後ろ。後ろの字は 二字（10 pt）＋ 後ろの括弧（5 pt）の後ろ。
        // （縦組の字の位置は字の上端なので、大きさの違う字は比べない）。
        assert!(direction == Direction::Tate || near(ko.0 - hon.0, 15.0), "{ko:?} {hon:?}");
        assert!(near(pos(&l, "後").0 - hon.0, 30.0), "{direction:?}");
        // 括弧の字形は全体の長さ（15 pt ＝ 1.5 em）に伸ばし、幅は半分。
        let brace = l
            .pages
            .iter()
            .flat_map(|p| p.all_items())
            .find_map(|i| match i {
                crate::display::DisplayItem::Glyphs(r) if r.text.contains('｛') => Some(r.clone()),
                _ => None,
            })
            .expect("括弧");
        let (stretch, width) = (Scaled(3 * 65536 / 2), Scaled(65536 / 2));
        let want = if direction == Direction::Yoko { (width, stretch) } else { (stretch, width) };
        assert_eq!((brace.x_scale, brace.y_scale), want, "{direction:?}");

        // 行取り 1 行：行送りは広げない（前後の行に重ねる）。
        let l = layout(Some(1));
        assert!(near(pos(&l, "本").1 - pos(&l, "前").1, 17.5), "{direction:?}");
        assert!(near(pos(&l, "次").1 - pos(&l, "前").1, 2.0 * 17.5), "{direction:?}");
    }
}

/// 振分けの中のルビ：ルビのある行の前（横組は上、縦組は右）にルビの分だけ空け、ルビは親文字の中央。
#[test]
fn furiwake_ruby() {
    use crate::doc::TcyPart;
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let ruby = crate::Ruby::new(crate::RubyKind::Group { base: "乙".into(), ruby: "おつ".into() });
        let fw =
            crate::Furiwake { items: vec![vec![tx("甲")], vec![vec![TcyPart::Ruby(ruby)]]], ..Default::default() };
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 20),
            blocks: vec![Block::Paragraph(para_of(vec![text("本"), inline(InlineKind::Furiwake(fw))]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let pos = |t: &str| {
            let g = glyph_of(&l, t);
            if direction == Direction::Yoko { (g.1, g.2) } else { (g.2, Sp(-g.1.0)) }
        };
        let (ko, otsu, o) = (pos("甲"), pos("乙"), pos("お"));
        // 行は 5 pt、ルビは 2.5 pt：甲と乙の間はルビの分だけ広い。
        assert_eq!(otsu.1 - ko.1, Sp(75 * pt / 10), "{direction:?}");
        // ルビは乙の前。ルビ（2 字 5 pt）は親文字（5 pt）と同じ幅で、乙は前に出ない。
        assert!(o.1 < otsu.1, "{direction:?}: {o:?} {otsu:?}");
        assert!((o.0 - otsu.0).0.abs() < 3 * pt, "{direction:?}: {o:?} {otsu:?}");
    }
}

/// 振分けの半角の括弧は欧文のフォントで組み、縦組では回す。括弧のない側は幅を取らない。
#[test]
fn furiwake_latin_bracket() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    for direction in [Direction::Yoko, Direction::Tate] {
        let fw = crate::Furiwake {
            items: vec![vec![tx("甲")], vec![tx("乙")]],
            brackets: [Some(crate::Bracket { kind: crate::BracketKind::Char('{'), width: Scaled::ONE }), None],
            ..Default::default()
        };
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 20),
            blocks: vec![Block::Paragraph(para_of(vec![text("本"), inline(InlineKind::Furiwake(fw)), text("後")]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let brace = glyph_of(&l, "{");
        let want = if direction == Direction::Yoko { crate::Rotation::Upright } else { crate::Rotation::Clockwise90 };
        assert_eq!(brace.4, want, "{direction:?}");
        // 本・括弧（全角）・甲（5 pt）・後：後ろに括弧の幅はない。
        let inline = |t: &str| {
            let g = glyph_of(&l, t);
            if direction == Direction::Yoko { g.1 } else { g.2 }
        };
        assert_eq!(inline("後") - inline("本"), Sp(25 * pt), "{direction:?}");
    }
}

/// 改行しない要素（`InlineStyle::no_break`、`\mbox`）：中では改行せず、行の末尾に収まらなければ全体を次の行へ送る。
#[test]
fn no_break_inline() {
    let Some(f) = fonts() else { return };
    let layout = |no_break: bool| {
        let mut kept = text("いうえお");
        kept.style.no_break = no_break;
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), Direction::Yoko, 20),
            blocks: vec![Block::Paragraph(para_of(vec![text(&"あ".repeat(17)), kept, text("か")]))],
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&doc, Mode::Preview { focus: None })
    };
    let line = |l: &crate::Layout, t: &str| glyph_of(l, t).2;
    let free = layout(false);
    assert_ne!(line(&free, "い"), line(&free, "お"), "改行しない指定がなければ、中で改行する");
    let kept = layout(true);
    assert_eq!(line(&kept, "い"), line(&kept, "お"));
    assert_ne!(line(&kept, "あ"), line(&kept, "い"));
}

/// タブ処理（JLReq §3.6）：タブ種ごとのそろえ、はみ出した後ろのタブ位置、タブ位置が残っていないときの次行、
/// リーダー（字・途中で断つ画像）。
#[test]
fn tab_settings() {
    use crate::display::{DisplayItem, RunRole};
    use crate::{Leader, ParagraphStyle, TabAlign, TabStop};
    let Some(f) = fonts() else { return };
    let zw = |n: i64| Sp(n * 10 * 65536);
    let tab = || Inline { kind: InlineKind::Tab, source: SourceSpan::default(), style: Default::default() };
    let stop = |n: i32, align, leader| TabStop { position: Length::Zw(Scaled(n * 65536)), align, leader };
    let image = Leader::Image {
        object: crate::Object { key: "dots.png".into(), ..Default::default() },
        length: Length::Zw(Scaled(3 * 65536)),
        cut: Some(Length::Zw(Scaled::ONE)),
    };
    let para = |inlines, tabs| Paragraph {
        inlines,
        style: ParagraphStyle { first_indent: Some(Length::Abs(Sp::ZERO)), ..Default::default() },
        tabs,
        spans: Vec::new(),
    };
    let doc = Document {
        counters: vec![],
        settings: settings(f, Direction::Yoko, 30),
        blocks: vec![
            Block::Paragraph(para(
                vec![text("あ"), tab(), text("一二"), tab(), text("三四"), tab(), text("1.5")],
                vec![
                    stop(5, TabAlign::Start, None),
                    stop(15, TabAlign::End, Some(Leader::Char('・'))),
                    stop(18, TabAlign::Char('.'), None),
                ],
            )),
            // 「甲」は 5 字目から 16 字目まではみ出す。次の「乙」は 15 字目を飛ばし 20 字目に、タブ位置の残って
            // いない「丙」は次の行の 5 字目に。
            Block::Paragraph(para(
                vec![text("い"), tab(), text("甲二三四五六七八九十一"), tab(), text("乙"), tab(), text("丙")],
                vec![
                    stop(5, TabAlign::Start, None),
                    stop(15, TabAlign::Start, None),
                    stop(20, TabAlign::Start, Some(image)),
                ],
            )),
        ],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, x0, y0, ..) = glyph_of(&l, "あ");
    let at = |t| {
        let (_, x, y, ..) = glyph_of(&l, t);
        (x - x0, y)
    };
    assert_eq!(at("一").0, zw(5));
    assert_eq!(at("三").0, zw(13), "右そろえ：末尾を 15 字目に");
    let (dot, _) = at(".");
    assert_eq!(dot, zw(18), "指定文字そろえ");
    // 字のリーダー：7 字目から 13 字目までの 6 字。
    let items: Vec<&DisplayItem> = l.pages.iter().flat_map(|p| p.all_items()).collect();
    let leaders: usize = items
        .iter()
        .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
        .filter(|r| r.role == RunRole::Leader)
        .map(|r| r.glyphs.len())
        .sum();
    assert_eq!(leaders, 6);
    // はみ出し・次の行。
    let (_, x1, y1, ..) = glyph_of(&l, "い");
    assert_eq!(glyph_of(&l, "乙").1 - x1, zw(20));
    let (_, hx, hy, ..) = glyph_of(&l, "丙");
    assert_eq!(hx - x1, zw(5));
    assert!(hy > y1);
    // 画像のリーダー：「乙」の前の 16 字目から 20 字目。単位（3 字）の位置は 3 字の倍数なので 18 字目から。
    // 残りの 2 字に単位は収まらず、断つ位置の 1 字までを描く。
    let objects: Vec<&crate::PlacedObject> =
        items.iter().filter_map(|i| if let DisplayItem::Object(o) = i { Some(o) } else { None }).collect();
    assert_eq!(objects.len(), 1, "{objects:?}");
    let o = objects[0];
    assert_eq!((o.rect.x - x1, o.rect.width), (zw(18), zw(3)));
    assert_eq!(o.clip.map(|c| (c.x, c.width)), Some((o.rect.x, zw(1))));
    let _ = y0;
}

/// 箇条書きのラベル：欄の中のそろえ、全行の下げ、欄より長いラベル、画像のラベル。
#[test]
fn list_labels() {
    use crate::display::DisplayItem;
    use crate::{LabelAlign, LabelContent, ListLabel, TcyPart};
    let Some(f) = fonts() else { return };
    let zw = |n: i64| Sp(n * 10 * 65536);
    let half = Sp(5 * 65536);
    let label = |content, width: i32, align| Inline {
        kind: InlineKind::ListLabel(ListLabel {
            content,
            width: Length::Zw(Scaled(width * 65536)),
            gap: Length::Zw(Scaled(32768)),
            align,
        }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let txt = |s: &str| LabelContent::Text(vec![crate::LabelPart::Plain(TcyPart::Text(s.into()))]);
    let doc = Document {
        counters: vec![],
        settings: settings(f, Direction::Yoko, 10),
        blocks: vec![
            Block::Paragraph(para_of(vec![label(txt("・"), 1, LabelAlign::Start), text("甲二三四五六七八九十乙")])),
            Block::Paragraph(para_of(vec![label(txt("10"), 2, LabelAlign::End), text("丙")])),
            Block::Paragraph(para_of(vec![label(txt("一二三"), 2, LabelAlign::Start), text("丁")])),
            Block::Paragraph(para_of(vec![
                label(
                    LabelContent::Object {
                        object: crate::Object { key: "b.png".into(), ..Default::default() },
                        length: Length::Zw(Scaled::ONE),
                    },
                    1,
                    LabelAlign::Start,
                ),
                text("戊"),
            ])),
        ],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let x = |t| glyph_of(&l, t).1;
    // 欄の始まり：行頭そろえのラベル「一二三」の最初の字（中点は字形が箱より前に出るので基準にしない）。
    let left = x("一");
    // 本文は欄（1 字）と間（二分）の後ろ。2 行目（九から）も同じ位置から（行長は 10 - 1.5 = 8.5 字で、8 字ずつ）。
    assert_eq!(x("甲") - left, zw(1) + half);
    assert_eq!(x("九") - left, zw(1) + half);
    // 行末そろえ：「10」は欄の終わりに寄る。
    assert!(x("1") > left + half);
    assert_eq!(x("丙") - left, zw(2) + half);
    // 欄より長いラベルは 1 行目の本文を送る。
    assert_eq!(x("丁") - left, zw(3) + half);
    // 画像のラベル。
    let o = l
        .pages
        .iter()
        .flat_map(|p| p.all_items())
        .find_map(|i| if let DisplayItem::Object(o) = i { Some(o.clone()) } else { None })
        .expect("画像のラベル");
    assert_eq!((o.rect.x, o.rect.width), (left, zw(1)));
    assert_eq!(x("戊") - left, zw(1) + half);
}

/// 文書全体最適化（`Mode::Compile`）：ページの問題がなければ段落最適化と同じに組み、孤立行を避ける罰なら、段落の
/// 最終行だけが次のページへ出るとき前の行も一緒に送る。結果は毎回同じ。
#[test]
fn compile_mode() {
    use crate::display::DisplayItem;
    let Some(f) = fonts() else { return };
    let paged = |lines: u32| {
        let mut s = settings(f.clone(), Direction::Yoko, 10);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
            lines_per_page: lines,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: crate::Pagination::for_direction(Direction::Yoko),
            columns: crate::Columns::default(),
        };
        s
    };
    // 本文の字の行（ページごとの行の位置の数）。
    let lines_of = |l: &crate::Layout| -> Vec<usize> {
        l.pages
            .iter()
            .map(|p| {
                let mut ys: Vec<Sp> = p
                    .all_items()
                    .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
                    .filter(|r| r.role == crate::display::RunRole::Text)
                    .flat_map(|r| r.glyphs.iter().map(|g| g.y))
                    .collect();
                ys.sort();
                ys.dedup();
                ys.len()
            })
            .collect()
    };
    let text50: String = "あいうえおかきくけこ".repeat(5);
    let doc = |lines, body: &str| Document {
        counters: vec![],
        settings: paged(lines),
        blocks: vec![Block::Paragraph(Paragraph {
            inlines: vec![text(body)],
            style: crate::ParagraphStyle { first_indent: Some(Length::Abs(Sp::ZERO)), ..Default::default() },
            tabs: Vec::new(),
            spans: Vec::new(),
        })],
        script_lang: None,
        spans: Vec::new(),
    };
    // 一ページに入る：段落最適化と同じ。
    let d = doc(8, &text50);
    let preview = Engine::new().layout(&d, Mode::Preview { focus: None });
    let compile = Engine::new().layout(&d, Mode::Compile);
    assert_eq!(preview.pages, compile.pages);
    // 6 行の段落を 5 行のページに：先頭から詰めると 2 ページ目は 1 行。孤立行を避ける罰（Strict）では 4 行と 2 行に
    // し（空き行一つ）、避けない罰（Loose、既定）では先頭から詰めたまま。
    let d = doc(5, &format!("{text50}さしすせそたちつ"));
    let preview = Engine::new().layout(&d, Mode::Preview { focus: None });
    assert_eq!(lines_of(&preview), [5, 1]);
    let strict = || Engine::with_penalties(crate::CompileStyle::Strict.penalties());
    let compile = strict().layout(&d, Mode::Compile);
    assert_eq!(lines_of(&compile), [4, 2]);
    assert!(compile.diagnostics.is_empty(), "{:?}", compile.diagnostics);
    assert_eq!(lines_of(&Engine::new().layout(&d, Mode::Compile)), [5, 1]);
    // 毎回同じ。
    assert_eq!(strict().layout(&d, Mode::Compile).pages, compile.pages);
}

/// 全面の浮動体：参照の位置のページの次のページを一枚使い、本文はその次のページへ続く。続けて書けば一枚ずつ。
#[test]
fn full_page_floats() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 4,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = |key: &str| {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: key.into(), ..Default::default() },
            lines: crate::BlockLines::Lines(2),
            length: None,
            align: Align::Center,
            float: Some(Float { area: FloatArea::Page, ..Float::default() }),
        })
    };
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("一")])),
        figure("a.png"),
        figure("b.png"),
        Block::Paragraph(para_of(vec![text("二")])),
    ];
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks.clone(),
                script_lang: None,
                spans: Vec::new(),
            },
            mode,
        );
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let page_of = |key: &str| {
            l.pages.iter().position(|p| p.all_items().any(|i| matches!(i, DisplayItem::Object(o) if o.key == key)))
        };
        // 「一」と「二」は同じページに入るが、浮動体は「一」のページの次から一枚ずつ。
        assert_eq!(glyph_of(&l, "一").0, 0);
        assert_eq!(glyph_of(&l, "二").0, 0);
        assert_eq!((page_of("a.png"), page_of("b.png")), (Some(1), Some(2)), "{mode:?}");
        assert_eq!(l.pages.len(), 3);
    }
}

/// 天地の浮動体（JLReq §4.3.4）：今の段の本文の後ろに入れば地に、入らなければ次のページの天に置き、本文は
/// 浮動体を避けて続ける。
#[test]
fn top_bottom_floats() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = |key: &str, lines| {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: key.into(), ..Default::default() },
            lines: crate::BlockLines::Lines(lines),
            length: None,
            align: Align::Center,
            float: Some(Float::default()),
        })
    };
    let para = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    // 1 ページ 8 行：本文 2 行の後ろに 3 行の図（地に入る）、本文 1 行、5 行の図（入らない：次のページの天）、本文。
    let blocks = vec![
        para(&"あ".repeat(18)),
        figure("a.png", 3),
        para("い"),
        figure("b.png", 5),
        para("う"),
        para(&format!("{}え", "お".repeat(40))),
    ];
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks.clone(),
                script_lang: None,
                spans: Vec::new(),
            },
            mode,
        );
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let rect_of = |key: &str| {
            l.pages.iter().enumerate().find_map(|(n, p)| {
                p.all_items().find_map(|i| match i {
                    DisplayItem::Object(o) if o.key == key => Some((n, o.rect)),
                    _ => None,
                })
            })
        };
        let (pa, ra) = rect_of("a.png").expect("a");
        let (pb, rb) = rect_of("b.png").expect("b");
        let (_, _, yi, ..) = glyph_of(&l, "い");
        let (pu, _, yu, ..) = glyph_of(&l, "う");
        // a は 1 ページ目の地（「い」「う」より下）。b は入らないので 2 ページ目の天で、そのページの本文はその下。
        assert_eq!((pa, pu), (0, 0), "{mode:?}");
        assert!(ra.y > yi && ra.y > yu, "{mode:?}: {ra:?} {yi:?} {yu:?}");
        assert_eq!(pb, 1, "{mode:?}");
        let ys: Vec<Sp> = l.pages[1]
            .all_items()
            .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
            .filter(|r| r.role == crate::display::RunRole::Text)
            .flat_map(|r| r.glyphs.iter().map(|g| g.y))
            .collect();
        assert!(!ys.is_empty() && ys.iter().all(|&y| y > rb.y + rb.height), "{mode:?}: {rb:?} {ys:?}");
    }
}

/// 回り込む浮動体（JLReq §4.3.3・§4.3.4）：横組の天の右寄せの図版の横の行は行末が短くなり、地の左寄せの図版の
/// 横の行は行頭が下がる。縦組の天地の浮動体は回り込む。プレビューとコンパイルの方式のどちらも。
#[test]
fn wrapping_floats() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea, WrapSide};
    let Some(f) = fonts() else { return };
    let zw = |n: i64| Sp(n * 10 * 65536);
    for dir in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), dir, 20);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(300 * 65536), height: Sp(300 * 65536) },
            lines_per_page: 10,
            head: Sp(10 * 65536),
            gutter: Sp(10 * 65536),
            pagination: crate::Pagination::for_direction(dir),
            columns: crate::Columns::default(),
        };
        let figure = |key: &str, area, wrap| {
            Block::Object(BlockObject {
                caption: None,
                object: crate::Object { key: key.into(), ..Default::default() },
                lines: crate::BlockLines::Lines(3),
                length: Some(Length::Zw(Scaled(6 * 65536))),
                align: Align::Center,
                float: Some(Float { area, wrap: Some(wrap), ..Float::default() }),
            })
        };
        let blocks = vec![
            figure("a.png", FloatArea::Top, WrapSide::Right),
            Block::Paragraph(para_of(vec![text(&"あ".repeat(120))])),
        ];
        for mode in [Mode::Preview { focus: None }, Mode::Compile] {
            let l = Engine::new().layout(
                &Document {
                    counters: vec![],
                    settings: s.clone(),
                    blocks: blocks.clone(),
                    script_lang: None,
                    spans: Vec::new(),
                },
                mode,
            );
            assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
            let page = &l.pages[0];
            let o = page
                .all_items()
                .find_map(|i| if let DisplayItem::Object(o) = i { Some(o.clone()) } else { None })
                .unwrap_or_else(|| panic!("{dir:?} {mode:?}: 図版が 1 ページ目にない（{} ページ）", l.pages.len()));
            // 本文の字の、行ごとの行の方向の広がり（横組は x、縦組は y）。
            let mut lines: std::collections::BTreeMap<i64, (Sp, Sp)> = Default::default();
            for r in page.all_items().filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None }) {
                for g in &r.glyphs {
                    let (along, across) = if dir == Direction::Yoko { (g.x, g.y) } else { (g.y, g.x) };
                    let e = lines.entry(across.0).or_insert((along, along));
                    e.0 = e.0.min(along);
                    e.1 = e.1.max(along);
                }
            }
            let lens: Vec<Sp> = lines.values().map(|(a, b)| *b - *a).collect();
            let (short, long) = (lens.iter().min().copied(), lens.iter().max().copied());
            // 横の行は 7 字分（図版 6 字と全角の空き）短い。
            let (short, long) = (short.expect("行"), long.expect("行"));
            assert!(long - short >= zw(6), "{dir:?} {mode:?}: {lens:?}");
            // 段落の最終行（短い）を除いて、図版の横の 3 行。
            let body = &lens[..lens.len() - 1];
            assert_eq!(body.iter().filter(|&&l| l < long - zw(3)).count(), 3, "{dir:?} {mode:?}: {lens:?} {o:?}");
        }
    }
}

/// 図版の前後に本文が数行だけ挟まるときの罰（`Rules::figure_lines`）：図版の後ろ、段の地までに本文が 2 行だけ
/// 残るとき、罰を課せばコンパイルの方式はその 2 行を次のページへ送り、課さなければ送らない。
#[test]
fn figure_lines_penalty() {
    use crate::{Align, BlockObject, FigureLines};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 6,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let para = |t: &str| {
        Block::Paragraph(Paragraph {
            inlines: vec![text(t)],
            style: crate::ParagraphStyle { first_indent: Some(Length::Abs(Sp::ZERO)), ..Default::default() },
            tabs: Vec::new(),
            spans: Vec::new(),
        })
    };
    let blocks = vec![
        para(&"あ".repeat(30)),
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: "fig.png".into(), ..Default::default() },
            lines: crate::BlockLines::Lines(1),
            length: None,
            align: Align::Center,
            float: None,
        }),
        para(&format!("い{}", "う".repeat(19))),
    ];
    let page_of_i = |s: &Settings| {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks.clone(),
                script_lang: None,
                spans: Vec::new(),
            },
            Mode::Compile,
        );
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        glyph_of(&l, "い").0
    };
    assert_eq!(page_of_i(&s), 0);
    s.rules.figure_lines = Some(FigureLines { lines: 2, penalty: 3000 });
    assert_eq!(page_of_i(&s), 1);
}

/// 浮動体の強制排出（`Block::FloatBarrier`）：次の段の天へ送られた図版を、後ろの本文より前に置く。
#[test]
fn float_barrier() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = Block::Object(BlockObject {
        caption: None,
        object: crate::Object { key: "fig.png".into(), ..Default::default() },
        lines: crate::BlockLines::Lines(3),
        length: None,
        align: Align::Center,
        float: Some(Float { area: FloatArea::Top, ..Float::default() }),
    });
    let layout = |barrier: bool| {
        let mut blocks = vec![Block::Paragraph(para_of(vec![text("前")])), figure.clone()];
        if barrier {
            blocks.push(Block::FloatBarrier);
        }
        blocks.push(Block::Paragraph(para_of(vec![text("後")])));
        Engine::new().layout(
            &Document { counters: vec![], settings: s.clone(), blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let fig_page = |l: &crate::Layout| {
        l.pages.iter().position(|p| p.all_items().any(|i| matches!(i, DisplayItem::Object(_)))).expect("図版")
    };
    // 排出しなければ「後」は 1 ページ目のまま、図版は 2 ページ目の天。
    let l = layout(false);
    assert_eq!((glyph_of(&l, "後").0, fig_page(&l)), (0, 1));
    // 排出すれば「後」は図版の後ろ（2 ページ目の図版の下）。
    let l = layout(true);
    assert_eq!((glyph_of(&l, "後").0, fig_page(&l)), (1, 1));
}

/// アンカーとページ参照：`Layout::anchors` にアンカーのページとノンブルが入り、ページ参照の箱にはそのノンブルが
/// 入る。箱の幅は決まっているので、参照のない組み方と行の位置が変わらない。参照先がなければ「??」と診断。
#[test]
fn anchors_and_page_refs() {
    use crate::{LabelAlign, PageRef};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 3,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let inline = |kind| Inline { kind, source: SourceSpan::default(), style: Default::default() };
    let page_ref = |name: &str, format: Option<&str>| {
        inline(InlineKind::PageRef(PageRef {
            name: name.into(),
            width: Length::Zw(Scaled(2 * 65536)),
            align: LabelAlign::End,
            tcy: false,
            format: format.map(Into::into),
            text: None,
        }))
    };
    let blocks_with = |target: &str, format: Option<&str>| {
        vec![
            Block::Paragraph(para_of(vec![text("参照"), page_ref(target, format), text("頁")])),
            Block::PageBreak(crate::PageBreak::Page),
            Block::PageBreak(crate::PageBreak::Page),
            Block::Paragraph(para_of(vec![text("前"), inline(InlineKind::Anchor("x".into())), text("的")])),
        ]
    };
    let blocks = |target: &str| blocks_with(target, None);
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s.clone(), blocks: blocks("x"), script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let a = l.anchors.iter().find(|a| a.name == "x").expect("アンカー");
    assert_eq!(a.page, glyph_of(&l, "的").0);
    let label = a.folio.expect("ノンブル").label();
    // 参照の箱の中にノンブルの字。「頁」の位置は箱の幅だけ「照」の後ろ（番号によらない）。
    let (_, x_ref, ..) = glyph_of(&l, &label);
    let (_, x_ka, ..) = glyph_of(&l, "照");
    let (_, x_page, ..) = glyph_of(&l, "頁");
    assert!(x_ref > x_ka && x_ref < x_page);
    assert_eq!(x_page - x_ka, Sp(30 * 65536));
    // 書式：ノンブルの番号を漢数字で。
    let number = a.folio.expect("ノンブル").number;
    let doc = Document {
        counters: vec![],
        settings: s.clone(),
        blocks: blocks_with("x", Some("一")),
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    glyph_of(&l, &crate::format_number("一", number).1);
    // 参照先がない。
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks: blocks("y"), script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert!(l.diagnostics.iter().any(|d| d.message.to_string().contains("`y`")), "{:?}", l.diagnostics);
    glyph_of(&l, "?");
}

/// 回り込む浮動体の横には、行長を決め直せない要素（見出しなど）を置かない：浮動体の占める行の後ろから置く。
#[test]
fn wrapping_float_skips_fixed_pieces() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea, WrapSide};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(300 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 10,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let blocks = vec![
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: "a.png".into(), ..Default::default() },
            lines: crate::BlockLines::Lines(3),
            length: Some(Length::Zw(Scaled(6 * 65536))),
            align: Align::Center,
            float: Some(Float { area: FloatArea::Top, wrap: Some(WrapSide::Right), ..Float::default() }),
        }),
        heading_of("見出し", 2, Scaled::ONE),
        Block::Paragraph(para_of(vec![text(&"あ".repeat(40))])),
    ];
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks.clone(),
                script_lang: None,
                spans: Vec::new(),
            },
            mode,
        );
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let r = l.pages[0]
            .all_items()
            .find_map(|i| if let DisplayItem::Object(o) = i { Some(o.rect) } else { None })
            .expect("図版");
        let (_, _, y, ..) = glyph_of(&l, "見");
        assert!(y > r.y + r.height, "{mode:?}: {y:?} {r:?}");
    }
}

/// 浮動体の版面の辺からのずれ（`Float::offset`）：負なら版面の外へずらし、本文の避ける範囲もその分狭くなる。
#[test]
fn float_offset_bleeds() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea, FloatOffset, WrapSide};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(300 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 10,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let em = Sp(10 * 65536);
    let minus_em = Length::Zw(Scaled(-65536));
    let blocks = vec![
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: "a.png".into(), ..Default::default() },
            lines: crate::BlockLines::Lines(3),
            length: Some(Length::Zw(Scaled(6 * 65536))),
            align: Align::Center,
            float: Some(Float {
                area: FloatArea::Top,
                wrap: Some(WrapSide::Right),
                offset: FloatOffset { head: minus_em, side: minus_em },
                ..Float::default()
            }),
        }),
        // 図版の横の行は 14 字（20 字から図版の 6 字と全角の空きを引き、外へずらした 1 字を戻す）。3 行取りの図版を
        // 1 字分上へずらしたので、横の行は 2 行。
        Block::Paragraph(para_of(vec![text(&format!("{}{}{}え", "あ".repeat(14), "い".repeat(14), "う".repeat(20)))])),
    ];
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks.clone(),
                script_lang: None,
                spans: Vec::new(),
            },
            mode,
        );
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let b = l.pages[0].region(crate::Region::TextBlock).unwrap();
        let r = l.pages[0]
            .all_items()
            .find_map(|i| if let DisplayItem::Object(o) = i { Some(o.rect) } else { None })
            .expect("図版");
        assert_eq!((r.y, r.x + r.width), (b.y - em, b.x + b.width + em), "{mode:?}");
        let (_, x_i, y_i, ..) = glyph_of(&l, "い");
        let (_, x_e, y_e, ..) = glyph_of(&l, "え");
        assert_eq!((x_e, y_e - y_i), (x_i, Sp(em.0 * 7 / 4 * 2)), "{mode:?}");
    }
}

/// 位置に依存する文言：参照先が同じページの前（上）・後ろ（下）、同じ見開きの別のページ、別の見開きのどこに
/// あるかで文言を選ぶ。参照先がなければ `after` と診断。
#[test]
fn place_refs() {
    use crate::{Align, BlockObject, PlaceRef};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = || {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: "f.png".into(), name: Some("fig".into()), ..Default::default() },
            lines: crate::BlockLines::Lines(2),
            length: None,
            align: Align::Center,
            float: None,
        })
    };
    let refer = |target: &str| {
        let r = PlaceRef {
            name: "r".into(),
            target: target.into(),
            before: "上図".into(),
            after: "下図".into(),
            spread_before: None,
            spread_after: Some("左ページの図".into()),
            earlier: None,
            later: Some("次ページの図".into()),
            text: None,
        };
        let place = Inline { kind: InlineKind::PlaceRef(r), source: SourceSpan::default(), style: Default::default() };
        Block::Paragraph(para_of(vec![text("本文"), place, text("参照")]))
    };
    let brk = || Block::PageBreak(crate::PageBreak::Page);
    let front = || Block::Paragraph(para_of(vec![text("前")]));
    // 1 ページ目は奇数（見開き 0）、2・3 ページ目が見開き 1。
    let cases = [
        (vec![figure(), refer("fig")], "上"),
        (vec![refer("fig"), figure()], "下"),
        (vec![refer("fig"), brk(), figure()], "次"),
        (vec![front(), brk(), refer("fig"), brk(), figure()], "左"),
    ];
    for (blocks, head) in cases {
        let l = Engine::new().layout(
            &Document { counters: vec![], settings: s.clone(), blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        );
        assert!(l.diagnostics.is_empty(), "{head}: {:?}", l.diagnostics);
        glyph_of(&l, head);
    }
    let l = Engine::new().layout(
        &Document { counters: vec![], settings: s, blocks: vec![refer("none")], script_lang: None, spans: Vec::new() },
        Mode::Preview { focus: None },
    );
    assert!(l.diagnostics.iter().any(|d| d.message.to_string().contains("`none`")), "{:?}", l.diagnostics);
    glyph_of(&l, "下");
}

/// 参照の費用（[`crate::Reference`]）：文書全体最適化は、参照先の浮動体を費用の小さいページ（ここでは偶数ページ）へ送る。
/// プレビューは参照を見ない。
#[test]
fn reference_costs() {
    use crate::{Align, BlockObject, Reference};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let blocks = |side: [u32; 2]| {
        let r = Reference { target: "fig".into(), by_spread: vec![0, 0, 0], side };
        let at = Inline { kind: InlineKind::Reference(r), source: SourceSpan::default(), style: Default::default() };
        vec![
            Block::Paragraph(para_of(vec![text("本文"), at, text("参照")])),
            Block::Object(BlockObject {
                caption: None,
                object: crate::Object { key: "f.png".into(), name: Some("fig".into()), ..Default::default() },
                lines: crate::BlockLines::Lines(2),
                length: None,
                align: Align::Center,
                float: Some(crate::Float::default()),
            }),
            Block::Paragraph(para_of(vec![text(&"い".repeat(10 * 12))])),
        ]
    };
    let page = |side, mode| {
        let l = Engine::new().layout(
            &Document {
                counters: vec![],
                settings: s.clone(),
                blocks: blocks(side),
                script_lang: None,
                spans: Vec::new(),
            },
            mode,
        );
        l.anchors.iter().find(|a| a.name == "fig").unwrap().page
    };
    assert_eq!(page([0, 0], Mode::Compile), 0);
    assert_eq!(page([0, 100_000], Mode::Compile), 1, "奇数ページに費用");
    assert_eq!(page([0, 100_000], Mode::Preview { focus: None }), 0);
    // 参照先が窓（見開きの差 1）の外にしか置けなければ、参照の費用を除いて組む。
    let far = |refer: bool| {
        let mut b = blocks([0, 0]);
        b.insert(1, Block::Paragraph(para_of(vec![text(&"う".repeat(10 * 8 * 5))])));
        if !refer {
            b[0] = Block::Paragraph(para_of(vec![text("本文参照")]));
        }
        let l = Engine::new().layout(
            &Document { counters: vec![], settings: s.clone(), blocks: b, script_lang: None, spans: Vec::new() },
            Mode::Compile,
        );
        l.anchors.iter().find(|a| a.name == "fig").unwrap().page
    };
    assert!(far(true) >= 4);
    assert_eq!(far(true), far(false));
}

/// 組み直しの打ち切り（[`crate::Relayout`]）：同じページなら長い文言、次のページなら短い文言を選ぶと、長い文言で
/// 図が次のページへ出て、短い文言で戻るので振動する。`stop_on_cycle` なら振動を見つけて打ち切る。
#[test]
fn relayout_stops_on_cycle() {
    use crate::{Align, BlockObject, PlaceRef, Relayout};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let r = PlaceRef {
        name: "r".into(),
        target: "fig".into(),
        before: "上".into(),
        after: "下".repeat(5),
        spread_before: None,
        spread_after: None,
        earlier: None,
        later: Some("次".into()),
        text: None,
    };
    let place = Inline { kind: InlineKind::PlaceRef(r), source: SourceSpan::default(), style: Default::default() };
    let blocks = vec![
        Block::Paragraph(para_of(vec![text(&"い".repeat(10 * 6 + 7)), place])),
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: "f.png".into(), name: Some("fig".into()), ..Default::default() },
            lines: crate::BlockLines::Lines(1),
            length: None,
            align: Align::Center,
            float: None,
        }),
    ];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let messages = |stop_on_cycle| {
        let mut e = Engine::new();
        e.set_relayout(Relayout { passes: 3, stop_on_cycle });
        let l = e.layout(&doc, Mode::Preview { focus: None });
        l.diagnostics.iter().map(|d| d.message.to_string()).collect::<Vec<_>>().join("\n")
    };
    assert!(messages(false).contains("定まらない"), "{}", messages(false));
    assert!(messages(true).contains("振動"), "{}", messages(true));
}

/// 行の調整の方針（JLReq §3.8.2）：追い込み優先は二つの読点の後ろの二分を詰めて一行に収め、追い出し限定は詰めずに
/// 次の行へ送る。
#[test]
fn push_out_only() {
    use crate::LineAdjust;
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let measure = Sp(s.ja_font_size().0 * 10);
    let lines = |s: &Settings, method| {
        let para = build(s, &para_of(vec![text("あいう、えお、かきくけ")]));
        line::break_lines(&para, measure, method).len()
    };
    // 段落最適化は、詰め切る行より二行に分けるほうを選ぶので、追い込み優先は貪欲法で見る。
    assert_eq!(lines(&s, Method::Greedy), 1, "追い込み優先");
    s.rules.adjust = LineAdjust::PushOutOnly;
    for method in [Method::Greedy, Method::Optimal] {
        assert_eq!(lines(&s, method), 2, "追い出し限定 {method:?}");
    }
    let para = build(&s, &para_of(vec![text("あいう、えお、かきくけ")]));
    assert!(para.glues.iter().all(|g| g.shrink.iter().all(|&x| x == Sp::ZERO)));
}

/// タブの前で改行するときも禁則を守る：行頭に「。」を、行末に「「」を置かない。
#[test]
fn tab_kinsoku() {
    use crate::{ParagraphStyle, TabAlign, TabStop};
    let Some(f) = fonts() else { return };
    let tab = || Inline { kind: InlineKind::Tab, source: SourceSpan::default(), style: Default::default() };
    let para = |a: &str, b: &str| {
        Block::Paragraph(Paragraph {
            inlines: vec![text(a), tab(), text(b)],
            style: ParagraphStyle { first_indent: Some(Length::Abs(Sp::ZERO)), ..Default::default() },
            tabs: vec![TabStop { position: Length::Zw(Scaled(65536)), align: TabAlign::Start, leader: None }],
            spans: Vec::new(),
        })
    };
    let doc = Document {
        counters: vec![],
        settings: settings(f, Direction::Yoko, 30),
        blocks: vec![para("甲乙", "。丙"), para("丁「", "戊己」")],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let y = |t| glyph_of(&l, t).2;
    assert_eq!(y("乙"), y("。"), "「。」を行頭に置かない");
    assert_ne!(y("甲"), y("乙"));
    assert_eq!(y("「"), y("戊"), "「「」を行末に置かない");
    assert_ne!(y("丁"), y("「"));
}

/// 結合文字は前の字と分けない（欧文の語の一部にする）。
#[test]
fn combining_mark() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 9);
    s.rules.hyphenate = false;
    let para = build(&s, &para_of(vec![text("Cafe\u{301}で")]));
    assert_eq!(para.units.len(), 2, "「Café」と「で」");
}

/// 欧文の語の中のアポストロフィでは分けない。語の中のハイフンの後ろでは、ハイフンを足さずに改行してよい。
#[test]
fn apostrophe_and_hard_hyphen() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 9);
    s.rules.hyphenate = false;
    assert_eq!(build(&s, &para_of(vec![text("don\u{2019}t")])).units.len(), 1);
    let para = build(&s, &para_of(vec![text("well-known")]));
    assert_eq!(para.units.len(), 2, "「well-」と「known」");
    assert!(para.seams[0].breakable && !para.seams[0].hyphen);
    // 狭い行ではハイフンの後ろで改行し、ハイフンは足さない（字形は 10）。
    let mut s = settings(f, Direction::Yoko, 2);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let doc = Document {
        counters: vec![],
        settings: s,
        blocks: vec![Block::Paragraph(para_of(vec![text("well-known")]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let glyphs: usize = l.pages[0]
        .items
        .iter()
        .map(|i| match i {
            crate::display::DisplayItem::Glyphs(r) => r.glyphs.len(),
            _ => 0,
        })
        .sum();
    assert_eq!(glyphs, 10);
    assert_ne!(glyph_of(&l, "w").2, glyph_of(&l, "k").2);
}

/// ハイフン類（cl-03）の幅：‐ は四分、゠ は二分（全角の字形のとき）。
#[test]
fn hyphen_class_width() {
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let em = s.ja_font_size();
    let width = |t: &str| build(&s, &para_of(vec![text(t)])).units[1].width;
    assert_eq!(width("あ\u{2010}あ"), Sp(em.0 / 4));
    assert_eq!(width("あ\u{30A0}あ"), Sp(em.0 / 2));
}

/// 任意の改行位置：改行しなければ `nobreak`、改行すれば前の行の末尾に `pre`、次の行の先頭に `post`。
#[test]
fn discretionary() {
    let Some(f) = fonts() else { return };
    let disc = |pre: &str, post: &str, nobreak: &str| {
        inline(InlineKind::Discretionary {
            pre: crate::DiscPart::from_text(pre),
            post: crate::DiscPart::from_text(post),
            nobreak: nobreak.into(),
            penalty: None,
        })
    };
    let texts_with = |chars: u32, inlines: Vec<Inline>, restore: bool| {
        let mut s = settings(f.clone(), Direction::Yoko, chars);
        s.rules.indent = Length::Abs(Sp::ZERO);
        s.rules.restore_iteration_mark = restore;
        let doc = Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(para_of(inlines))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        // 行ごとの字。
        let mut lines: Vec<(Sp, String)> = Vec::new();
        for item in l.pages[0].all_items() {
            let crate::display::DisplayItem::Glyphs(r) = item else { continue };
            for (k, g) in r.glyphs.iter().enumerate() {
                let t = r.glyph_text(k).trim_start_matches(['\n', ' ']).to_string();
                match lines.iter_mut().find(|(y, _)| *y == g.y) {
                    Some((_, s)) => s.push_str(&t),
                    None => lines.push((g.y, t)),
                }
            }
        }
        lines.sort();
        lines.into_iter().map(|(_, s)| s).collect::<Vec<_>>()
    };
    let texts = |chars: u32, inlines: Vec<Inline>| texts_with(chars, inlines, false);
    // 行頭の「々」を元の漢字に戻す。
    let sasaki = || vec![text("あいうえ佐"), disc("", "佐", "々"), text("木です")];
    assert_eq!(texts(20, sasaki()), ["あいうえ佐々木です"]);
    assert_eq!(texts(5, sasaki()), ["あいうえ佐", "佐木です"]);
    // 字の増えるハイフネーション。
    let zucker = || vec![text("あいう Zu"), disc("k-", "k", "ck"), text("er")];
    assert_eq!(texts(20, zucker()), ["あいうZucker"]);
    assert_eq!(texts(6, zucker()), ["あいうZuk-", "ker"]);
    // 規則で、漢字の直後の「々」を同じにする。
    assert_eq!(texts_with(5, vec![text("あいうえ佐々木です")], true), ["あいうえ佐", "佐木です"]);
    assert_eq!(texts_with(20, vec![text("あいうえ佐々木です")], true), ["あいうえ佐々木です"]);
    // 改行しない罰なら、ここで改行しない。
    let forbid = inline(InlineKind::Discretionary {
        pre: Vec::new(),
        post: crate::DiscPart::from_text("佐"),
        nobreak: "々".into(),
        penalty: Some(InlineKind::FORBID_BREAK),
    });
    assert_ne!(texts(5, vec![text("あいうえ佐"), forbid, text("木です")])[1], "佐木です");
    // 合字の中のハイフネーションの位置（自動・任意のハイフン）。合字のないフォントでも同じに組める。
    for word in ["office", "of\u{AD}fice"] {
        assert_eq!(texts(2, vec![text(word)]).concat().replace('\u{FB03}', "ffi"), "of-fice", "{word}");
        assert_eq!(texts(2, vec![text(word)]).len(), 2, "{word}");
    }
}

/// 書式の境目でも、続く欧文の字の間のカーニングを入れる（`A` と傍線を引いた `V`）。
#[test]
fn kerning_across_styles() {
    use crate::{InlineStyle, LineStyle};
    let Some(f) = fonts() else { return };
    let s = settings(f, Direction::Yoko, 20);
    let width = |p: &Para| {
        p.units.iter().map(|u| u.width).sum::<Sp>()
            + p.seams.iter().map(|s| p.glue(s.mid).natural + s.mid.kern).sum::<Sp>()
    };
    let plain = build(&s, &para_of(vec![text("AV")]));
    let mut v = text("V");
    v.style = InlineStyle { strike: Some(LineStyle::Solid), ..Default::default() };
    let split = build(&s, &para_of(vec![text("A"), v]));
    assert_eq!(split.units.len(), 2);
    assert_eq!(width(&split), width(&plain));
    assert!(split.seams[0].mid.kern < Sp::ZERO, "フォントに A・V のカーニングがある");
}

/// 同じエンジンで先頭に見出しを挿入しても、本文に古い番号が残らない。
#[test]
fn counter_cache_after_heading_insert() {
    let Some(f) = fonts() else { return };
    let step = Inline::new(InlineKind::Step { counter: "章".into(), label: None }, SourceSpan::default());
    let heading = Block::Heading(crate::Heading { paragraph: para_of(vec![step, text("章")]), ..Default::default() });
    let number = Inline::new(
        InlineKind::Counter(crate::CounterText { counter: "章".into(), format: "一".into(), text: None, tcy: false }),
        SourceSpan::default(),
    );
    let mut doc = Document {
        settings: settings(f, Direction::Yoko, 20),
        counters: vec![],
        blocks: vec![heading.clone(), Block::Paragraph(para_of(vec![number]))],
        script_lang: None,
        spans: Vec::new(),
    };
    let mode = Mode::Preview { focus: None };
    let mut engine = Engine::new();
    glyph_of(&engine.layout(&doc, mode), "一");
    doc.blocks.insert(0, heading);
    let updated = engine.layout(&doc, mode);
    glyph_of(&updated, "二");
    assert_eq!(updated.pages, Engine::new().layout(&doc, mode).pages);
}

/// キャプションで増えた行取りごと図を次のページに送り、図の指定した側に文字を置く。
#[test]
fn caption_moves_with_float() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 12);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        head: Sp::PT,
        gutter: Sp::PT,
        lines_per_page: 4,
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: Default::default(),
    };
    for mode in [Mode::Compile, Mode::Preview { focus: None }] {
        for side in [crate::CaptionSide::Before, crate::CaptionSide::After] {
            let note = inline(InlineKind::Note(crate::Note {
                kind: crate::NoteKind::Footnote,
                body: vec![para_of(vec![text("注釈")])],
            }));
            let mut c = crate::Caption::new(para_of(vec![text("図"), note]));
            c.side = side;
            c.gap = Length::Zw(Scaled::ONE);
            let mut doc = Document {
                settings: s.clone(),
                counters: vec![],
                blocks: vec![
                    Block::Paragraph(para_of(vec![text("前")])),
                    Block::Object(crate::BlockObject {
                        object: crate::Object { key: "fig".into(), ..Default::default() },
                        caption: None,
                        lines: crate::BlockLines::Lines(2),
                        length: None,
                        align: crate::Align::Center,
                        float: Some(crate::Float::default()),
                    }),
                    Block::Paragraph(para_of(vec![text("後")])),
                ],
                script_lang: None,
                spans: Vec::new(),
            };
            let figure = |l: &crate::Layout| {
                l.pages
                    .iter()
                    .enumerate()
                    .find_map(|(n, p)| {
                        p.all_items().find_map(|i| match i {
                            crate::DisplayItem::Object(o) if o.key == "fig" => Some((n, o.rect)),
                            _ => None,
                        })
                    })
                    .unwrap()
            };
            let (plain, r0) = figure(&Engine::new().layout(&doc, mode));
            let Block::Object(o) = &mut doc.blocks[1] else { unreachable!() };
            o.caption = Some(c);
            let layout = Engine::new().layout(&doc, mode);
            let (page, rect) = figure(&layout);
            let (cap, _, y, ..) = glyph_of(&layout, "図");
            assert_eq!(cap, page);
            assert!(glyph_of(&layout, "釈").0 >= cap);
            assert!(page > plain);
            assert_eq!(rect.height, r0.height);
            match side {
                crate::CaptionSide::Before => assert!(y < rect.y),
                crate::CaptionSide::After => assert!(y > rect.y + rect.height),
            }
        }
    }
}

/// 縦組の扉でも図の行長で折り返し、図版の右（前）または左（後）に置く。
#[test]
fn title_caption_vertical_lines() {
    let Some(f) = fonts() else { return };
    for side in [crate::CaptionSide::Before, crate::CaptionSide::After] {
        let mut caption = crate::Caption::new(para_of(vec![text("甲乙丙丁")]));
        caption.side = side;
        caption.paragraph.style.first_indent = Some(Length::default());
        let figure = crate::BlockObject {
            caption: Some(caption),
            object: crate::Object { key: "figure".into(), ..Default::default() },
            lines: crate::BlockLines::Lines(2),
            length: Some(Length::Zw(Scaled(2 * 65536))),
            align: crate::Align::End,
            float: None,
        };
        let doc = Document {
            settings: settings(f.clone(), Direction::Tate, 16),
            counters: vec![],
            blocks: vec![Block::TitlePage(crate::TitlePage {
                content: vec![crate::TitleItem::Object(figure)],
                ..Default::default()
            })],
            script_lang: None,
            spans: Vec::new(),
        };
        assert_eq!(doc.numbered_paragraphs().count(), 0);
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: Some(0) });
        let rect = layout.pages[0]
            .all_items()
            .find_map(|i| match i {
                crate::DisplayItem::Object(o) => Some(o.rect),
                _ => None,
            })
            .unwrap();
        let (_, first, y, ..) = glyph_of(&layout, "甲");
        let (_, next, y2, ..) = glyph_of(&layout, "丙");
        assert!(next < first);
        assert_eq!(y, y2);
        // 縦組の y は HarfBuzz のオフセットを含む字形原点。同じ段落の行頭からのずれを差し引く。
        let mut reference = doc.clone();
        reference.settings.page.chars_per_line = 2;
        let Block::TitlePage(t) = &doc.blocks[0] else { unreachable!() };
        let crate::TitleItem::Object(o) = &t.content[0] else { unreachable!() };
        reference.blocks = vec![Block::Paragraph(o.caption.as_ref().unwrap().paragraph.clone())];
        let standalone = Engine::new().layout(&reference, Mode::Preview { focus: None });
        let (_, _, origin_offset, ..) = glyph_of(&standalone, "甲");
        assert_eq!(rect.y, Sp(doc.settings.ja_font_size().0 * 14));
        assert_eq!(y - origin_offset, rect.y);
        match side {
            crate::CaptionSide::Before => assert!(next >= rect.x + rect.width),
            crate::CaptionSide::After => assert!(first <= rect.x),
        }
    }
}

/// 地の浮動体の注は段を閉じるときに集まる。先に原稿に書いた注を先に置く。
#[test]
fn caption_and_body_footnotes_share_column() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 18);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(300 * 65536), height: Sp(300 * 65536) },
        lines_per_page: 10,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: Default::default(),
    };
    let footnote = |t| {
        inline(InlineKind::Note(crate::Note { kind: crate::NoteKind::Footnote, body: vec![para_of(vec![text(t)])] }))
    };
    let doc = Document {
        settings: s,
        counters: vec![],
        blocks: vec![
            Block::Paragraph(para_of(vec![text("本文"), footnote("菊")])),
            Block::Object(crate::BlockObject {
                caption: Some(crate::Caption::new(para_of(vec![text("図"), footnote("梅")]))),
                object: crate::Object { key: "figure".into(), ..Default::default() },
                lines: crate::BlockLines::Lines(2),
                length: None,
                align: crate::Align::Center,
                float: Some(crate::Float { area: crate::FloatArea::Bottom, ..Default::default() }),
            }),
            Block::Paragraph(para_of(vec![text("続き"), footnote("桜")])),
        ],
        script_lang: None,
        spans: Vec::new(),
    };
    for mode in [Mode::Preview { focus: None }, Mode::Compile] {
        let layout = Engine::new().layout(&doc, mode);
        assert!(layout.diagnostics.is_empty(), "{:?}", layout.diagnostics);
        let page = &layout.pages[0];
        let figure = page
            .all_items()
            .find_map(|i| match i {
                crate::DisplayItem::Object(o) if o.key == "figure" => Some(o.rect),
                _ => None,
            })
            .unwrap();
        let (_, column) = page.regions.iter().find(|(region, _)| *region == crate::Region::Column(0)).unwrap();
        let mut previous = figure.y + figure.height;
        for t in ["菊", "梅", "桜"] {
            let (page, x, y, ..) = glyph_of(&layout, t);
            assert_eq!(page, 0, "{mode:?}: {t}");
            assert!(column.x <= x && x < column.x + column.width);
            assert!(previous < y && y < column.y + column.height, "{mode:?}: {t}");
            previous = y;
        }
    }
}

/// キャッシュを書き出して別のエンジンで読めば、読んだ項目を使って同じ結果を組む。ヘッダーが合わなければ読まない。
#[cfg(feature = "cache")]
#[test]
fn cache_round_trip() {
    let Some(f) = fonts() else { return };
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("あいうえおかきくけこ")])),
        Block::Paragraph(para_of(vec![text("さしすせそ Waritsuke")])),
    ];
    let doc = Document {
        settings: settings(f, Direction::Yoko, 8),
        counters: vec![],
        blocks,
        script_lang: None,
        spans: Vec::new(),
    };
    let mut first = Engine::new();
    let expected = first.layout(&doc, Mode::Preview { focus: None });
    let mut bytes = Vec::new();
    first.save_cache(&mut bytes).unwrap();

    let mut second = Engine::new();
    assert!(second.load_cache(bytes.as_slice()).unwrap());
    assert_eq!(second.cache_keys(), first.cache_keys());
    assert!(!second.cache_keys().0.is_empty());
    assert_eq!(second.layout(&doc, Mode::Preview { focus: None }), expected);

    let mut broken = bytes.clone();
    broken[0] ^= 0xff;
    let mut third = Engine::new();
    assert!(!third.load_cache(broken.as_slice()).unwrap());
    assert!(third.cache_keys().0.is_empty());
}

/// 字の色：書式の塗り・輪郭が字形の並びの塗り・線になり、傍線も字の塗りで引く。同じ色は色の表に一つ。色を
/// 使わない文書の色の表は空。色が変われば差分に出る。独自の色空間は言い換えの関数で外典を作り、正典は指定のまま。
#[test]
fn colored_text() {
    use crate::{Color, DisplayItem, Fill, Stroke};
    let Some(f) = fonts() else { return };
    let red = Color::Srgb { r: Scaled::ONE, g: Scaled(0), b: Scaled(0) };
    let hsv = Color::Custom { space: "x-hsv".into(), components: vec![Scaled(0)], fallback: None };
    let styled = |t: &str, fill: Option<Color>, stroke: bool, side: bool| {
        let mut i = text(t);
        i.style.fill = fill.map(Fill::new);
        if stroke {
            i.style.stroke = Some(Stroke::new(red.clone(), Length::Abs(Sp(65536 / 4))));
        }
        if side {
            i.style.side_line = Some(crate::LineStyle::Solid);
        }
        i
    };
    let doc = |inlines: Vec<Inline>| Document {
        settings: settings(f.clone(), Direction::Yoko, 20),
        counters: vec![],
        blocks: vec![Block::Paragraph(para_of(inlines))],
        script_lang: None,
        spans: Vec::new(),
    };
    let colored = doc(vec![
        styled("赤", Some(red.clone()), false, true),
        styled("黒", None, true, false),
        styled("朱", Some(red.clone()), false, false),
        styled("独", Some(hsv.clone()), false, false),
    ]);
    let mut e = Engine::new();
    e.set_custom_colors(|space, _| (space == "x-hsv").then_some(Color::Gray(Scaled(32768))));
    let l = e.layout(&colored, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    // 赤（塗りと線）と独自の色空間の二つ。
    assert_eq!(l.colors.len(), 2, "{:?}", l.colors);
    assert_eq!(l.colors[0].canon, red);
    assert_eq!(l.colors[1].canon, hsv);
    assert_eq!(l.colors[1].apocrypha.gray, Scaled(32768));
    let runs: Vec<&crate::GlyphRun> =
        l.pages[0].all_items().filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None }).collect();
    let run_of = |t: &str| *runs.iter().find(|r| r.text.contains(t)).unwrap();
    let red_paint = run_of("赤").fill.expect("赤の塗り");
    assert_eq!(red_paint.color.0, 0);
    assert_eq!(run_of("朱").fill, Some(red_paint));
    assert_eq!(run_of("黒").fill, None);
    assert_eq!(run_of("黒").stroke, Some((red_paint, Sp(65536 / 4))));
    assert_eq!(run_of("独").fill.map(|p| p.color.0), Some(1));
    // 傍線は字の塗りで引く。
    let rule = l.pages[0].all_items().find_map(|i| if let DisplayItem::Rule(r) = i { Some(*r) } else { None });
    assert_eq!(rule.expect("傍線").fill, Some(red_paint));
    // 言い換えの関数がなければ黒にして知らせる。
    let plain_engine = Engine::new().layout(&colored, Mode::Preview { focus: None });
    assert_eq!(plain_engine.colors[1].apocrypha, crate::Apocrypha::from_color(&Color::BLACK).unwrap());
    assert!(
        plain_engine.diagnostics.iter().any(|d| d.message == crate::Message::ColorUnresolved { space: "x-hsv".into() })
    );
    // 色を使わない文書の色の表は空。色が変われば差分に出る。
    let plain = Engine::new().layout(&doc(vec![text("赤黒朱独")]), Mode::Preview { focus: None });
    assert!(plain.colors.is_empty());
    assert!(l.diff(&plain).colors_changed);
    assert!(!l.diff(&l).colors_changed);
}

/// ページなしのモード：区画（[`crate::Page`]）はブロック一つずつ。長い段落も一つの区画に入れ、区画の大きさは
/// 中身に合わせる（横組は高さ、縦組は幅）。文書の末尾にまとめる脚注も一つの区画。
#[test]
fn unpaged_sections_per_block() {
    let Some(f) = fonts() else { return };
    let note = |t: &str| Inline {
        kind: InlineKind::Note(crate::Note { kind: crate::NoteKind::Footnote, body: vec![para_of(vec![text(t)])] }),
        ..text("")
    };
    for direction in [Direction::Yoko, Direction::Tate] {
        let long = "あ".repeat(10 * 30 - 1); // 字下げの 1 字と合わせて 30 行。
        let doc = Document {
            counters: vec![],
            settings: settings(f.clone(), direction, 10),
            blocks: vec![
                Block::Paragraph(para_of(vec![text("一"), note("注")])),
                heading_of("見", 3, Scaled::ONE),
                Block::Paragraph(para_of(vec![text(&long)])),
                Block::BlankLines(2),
            ],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        // 4 つのブロックと、末尾にまとめた脚注（ページなしのモードの脚注は文書の末尾に置く）。
        assert_eq!(l.pages.len(), 5, "{direction:?}");
        let pitch = Sp(10 * 65536 * 7 / 4);
        let extent = |p: &crate::Page| if direction == Direction::Yoko { p.height } else { p.width };
        // 見出しは 3 行取り、長い段落は 30 行、空き行は 2 行（区画の端に行間の半分ずつ）。
        let leading = Sp(pitch.0 - 10 * 65536);
        assert_eq!(extent(&l.pages[1]), Sp(pitch.0 * 3 - leading.0) + leading, "{direction:?}");
        assert_eq!(extent(&l.pages[2]), Sp(pitch.0 * 30 - leading.0) + leading, "{direction:?}");
        assert_eq!(extent(&l.pages[3]), Sp(pitch.0 * 2 - leading.0) + leading, "{direction:?}");
        assert_eq!(extent(&l.pages[0]), pitch, "{direction:?}");
        let note_page =
            l.pages[4].all_items().any(|i| matches!(i, crate::DisplayItem::Glyphs(r) if r.text.contains('注')));
        assert!(note_page, "{direction:?}");
    }
}

#[test]
fn special_spans() {
    use crate::{BlockSpan, DisplayItem, InlineSpan, Special, SpecialRole};
    let Some(f) = fonts() else { return };
    let long = "長い文字列が行をまたいで続くので節の断片は行ごとに分かれるはずである";
    let mut first = para_of(vec![text("前置き"), text(long), text("内側"), text("後")]);
    let mut doc = Document {
        settings: settings(f.clone(), Direction::Yoko, 20),
        counters: vec![],
        blocks: vec![
            Block::Paragraph(first.clone()),
            Block::Paragraph(para_of(vec![text("二つ目の段落")])),
            Block::Paragraph(para_of(vec![text("三つ目の段落")])),
        ],
        script_lang: Some("javascript".into()),
        spans: Vec::new(),
    };
    let plain = Engine::new().layout(&doc, Mode::Preview { focus: None });
    first.spans = vec![
        InlineSpan { range: 2..4, special: Special::new(SpecialRole::Custom("x".into()), "交差") },
        InlineSpan { range: 2..3, special: Special::new(SpecialRole::Mark, "内") },
        InlineSpan { range: 1..3, special: Special::new(SpecialRole::Link, "外") },
    ];
    doc.blocks[0] = Block::Paragraph(first);
    doc.spans = vec![
        BlockSpan { range: 2..9, special: Special::new(SpecialRole::Formula, "範囲外") },
        BlockSpan { range: 1..3, special: Special::new(SpecialRole::Script { lang: None }, "台本") },
    ];
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    // 1. 字の位置とページは同じ。
    let glyphs = |l: &crate::Layout| -> Vec<Vec<(u32, Sp, Sp)>> {
        l.pages
            .iter()
            .map(|p| {
                let mut v: Vec<_> = p
                    .all_items()
                    .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
                    .flat_map(|r| r.glyphs.iter().map(|g| (g.id, g.x, g.y)))
                    .collect();
                v.sort();
                v
            })
            .collect()
    };
    assert!(glyphs(&plain).iter().any(|p| !p.is_empty()), "字がない");
    assert_eq!(glyphs(&plain), glyphs(&l));
    assert!(plain.specials.is_empty());
    // 3. 入れ子と交差・範囲外。
    let crossing = l.diagnostics.iter().filter(|d| matches!(d.message, crate::Message::SpecialCrossing { .. })).count();
    let out = l.diagnostics.iter().filter(|d| matches!(d.message, crate::Message::SpecialOutOfRange { .. })).count();
    assert_eq!((crossing, out), (1, 1), "{:?}", l.diagnostics);
    let summary: Vec<(&SpecialRole, &str, Option<u32>)> =
        l.specials.iter().map(|s| (&s.role, s.key.as_str(), s.parent)).collect();
    assert_eq!(
        summary,
        vec![
            (&SpecialRole::Link, "外", None),
            (&SpecialRole::Mark, "内", Some(0)),
            (&SpecialRole::Script { lang: Some("javascript".into()) }, "台本", None),
        ]
    );
    // 2. 行をまたぐ節は行ごとの断片になる。内の節の断片は外の節の断片に含まれる。
    assert!(l.specials[0].fragments.len() >= 2, "{:?}", l.specials[0].fragments);
    assert_eq!(l.specials[1].fragments.len(), 1);
    let (pg, inner) = l.specials[1].fragments[0];
    assert!(
        l.specials[0]
            .fragments
            .iter()
            .any(|&(p, r)| p == pg && r.x <= inner.x && r.x + r.width >= inner.x + inner.width && r.y == inner.y)
    );
    assert_eq!(l.specials[2].fragments.len(), 2);
    // 4. 字形の並びは節の境で分かれ、一番内側の節を指す。
    let runs: Vec<&crate::GlyphRun> = l
        .pages
        .iter()
        .flat_map(|p| p.all_items())
        .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
        .collect();
    let special_of = |t: &str| runs.iter().find(|r| r.text.contains(t)).map(|r| r.special).unwrap();
    assert_eq!(special_of("前置き"), None);
    assert_eq!(special_of("内側"), Some(1));
    assert_eq!(special_of("長い"), Some(0));
    assert_eq!(special_of("後"), None);
    assert_eq!(special_of("二つ目"), Some(2));
    assert!(runs.iter().all(|r| !(r.text.contains("内側") && r.text.contains("後"))));
    // 差分。
    assert!(l.diff(&plain).specials_changed);
    assert!(!l.diff(&l).specials_changed);
}

#[test]
fn background_fill() {
    use crate::{Color, DisplayItem, Fill};
    let Some(f) = fonts() else { return };
    let doc = |bg: bool| {
        let mut a = text("地色");
        let mut b = text("続き");
        if bg {
            a.style.background = Some(Fill::new(Color::Gray(Scaled(0))));
            b.style.background = Some(Fill::new(Color::Gray(Scaled(0))));
        }
        Document {
            settings: settings(f.clone(), Direction::Yoko, 20),
            counters: vec![],
            blocks: vec![Block::Paragraph(para_of(vec![text("前"), a, b, text("後")]))],
            script_lang: None,
            spans: Vec::new(),
        }
    };
    let plain = Engine::new().layout(&doc(false), Mode::Preview { focus: None });
    let l = Engine::new().layout(&doc(true), Mode::Preview { focus: None });
    let items: Vec<&DisplayItem> = l.pages[0].all_items().collect();
    let glyphs_of = |l: &crate::Layout| -> Vec<(u32, Sp, Sp)> {
        l.pages[0]
            .all_items()
            .filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None })
            .flat_map(|r| r.glyphs.iter().map(|g| (g.id, g.x, g.y)))
            .collect()
    };
    assert!(!glyphs_of(&plain).is_empty(), "字がない");
    assert_eq!(glyphs_of(&plain), glyphs_of(&l));
    // 続く二つの要素は一つの矩形にまとまり、字より前（下）に置く。
    let rules: Vec<(usize, &crate::RuleItem)> = items
        .iter()
        .enumerate()
        .filter_map(|(k, i)| if let DisplayItem::Rule(r) = i { Some((k, r)) } else { None })
        .collect();
    assert_eq!(rules.len(), 1, "{rules:?}");
    let (k, r) = rules[0];
    assert!(r.fill.is_some());
    let first_glyph = items.iter().position(|i| matches!(i, DisplayItem::Glyphs(_))).unwrap();
    assert!(k < first_glyph);
    // 「地色続き」の四字の送りを覆い、「前」「後」は覆わない。
    let xs: Vec<Sp> = glyphs_of(&l).iter().map(|g| g.1).collect();
    assert!(r.rect.x > xs[0] && r.rect.x <= xs[1]);
    assert!(r.rect.x + r.rect.width <= *xs.last().unwrap());
    assert_eq!(l.colors.len(), 1);
}

#[test]
fn page_color() {
    use crate::{Color, Fill};
    let Some(f) = fonts() else { return };
    let mut s = settings(f.clone(), Direction::Yoko, 20);
    s.page.color = Some(Fill::new(Color::Gray(Scaled(32768))));
    let p = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    let red = Color::Srgb { r: Scaled::ONE, g: Scaled(0), b: Scaled(0) };
    let doc = Document {
        settings: s,
        counters: vec![],
        blocks: vec![
            p("一"),
            Block::PageColor(Some(Fill::new(red.clone()))),
            p("二"),
            p("三"),
            Block::PageColor(None),
            p("四"),
        ],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert_eq!(l.pages.len(), 4, "ページなしのモードの区画はブロックごと");
    let colors: Vec<Option<&Color>> =
        l.pages.iter().map(|pg| pg.color.map(|c| &l.colors[c.color.0 as usize].canon)).collect();
    assert_eq!(colors, vec![Some(&Color::Gray(Scaled(32768))), Some(&red), Some(&red), None]);
    // 地の色は字の位置を変えない。
    let mut plain = doc.clone();
    plain.blocks.retain(|b| !matches!(b, Block::PageColor(_)));
    plain.settings.page.color = None;
    let pl = Engine::new().layout(&plain, Mode::Preview { focus: None });
    assert_eq!(
        pl.pages.iter().map(|p| &p.items).collect::<Vec<_>>(),
        l.pages.iter().map(|p| &p.items).collect::<Vec<_>>()
    );
}

/// 注の本文の中の節と、罫・波線・外部オブジェクトの節（[`crate::RuleItem::special`] など）。
#[test]
fn special_in_notes_and_items() {
    use crate::{
        DisplayItem, InlineObject, InlineSpan, InlineStyle, LineStyle, Note, NoteKind, Object, ObjectWrap, Special,
        SpecialRole,
    };
    let Some(f) = fonts() else { return };
    let mut body = para_of(vec![text("注の"), text("リンク"), text("本文")]);
    body.spans = vec![InlineSpan { range: 1..2, special: Special::new(SpecialRole::Link, "注") }];
    let note = Inline {
        kind: InlineKind::Note(Note { kind: NoteKind::Endnote, body: vec![body] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let mut struck = text("線");
    struck.style = InlineStyle { strike: Some(LineStyle::Solid), ..Default::default() };
    let mut wavy = text("波");
    wavy.style = InlineStyle { side_line: Some(LineStyle::Wavy), ..Default::default() };
    let object = Inline {
        kind: InlineKind::Object(InlineObject {
            object: Object { key: "eq".into(), ..Object::default() },
            length: Length::Zw(Scaled(65536)),
            lines: 1,
            wrap: ObjectWrap::Expand,
            descent: None,
        }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let mut p = para_of(vec![text("前"), struck, wavy, object, text("後"), note]);
    p.spans = vec![InlineSpan { range: 1..4, special: Special::new(SpecialRole::Mark, "印") }];
    let doc = Document {
        settings: settings(f.clone(), Direction::Yoko, 20),
        counters: vec![],
        blocks: vec![Block::Paragraph(p), Block::Endnotes],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let keys: Vec<&str> = l.specials.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["印", "注"]);
    // 注の本文の節：合印の外なので親はない。後注の行の断片を持ち、字形の並びが指す。
    assert_eq!(l.specials[1].parent, None);
    assert_eq!(l.specials[1].fragments.len(), 1);
    let items: Vec<&DisplayItem> = l.pages.iter().flat_map(|p| p.all_items()).collect();
    let run = items
        .iter()
        .find_map(|i| if let DisplayItem::Glyphs(r) = i { r.text.contains("リンク").then_some(r) } else { None })
        .expect("注の本文がない");
    assert_eq!(run.special, Some(1));
    // 罫・波線・外部オブジェクトは包む節を指す。
    let rules: Vec<Option<u32>> =
        items.iter().filter_map(|i| if let DisplayItem::Rule(r) = i { Some(r.special) } else { None }).collect();
    let waves: Vec<Option<u32>> =
        items.iter().filter_map(|i| if let DisplayItem::Wave(w) = i { Some(w.special) } else { None }).collect();
    let objects: Vec<Option<u32>> =
        items.iter().filter_map(|i| if let DisplayItem::Object(o) = i { Some(o.special) } else { None }).collect();
    assert_eq!((rules, waves, objects), (vec![Some(0)], vec![Some(0)], vec![Some(0)]));
}

/// コードブロック（[`crate::CodeBlock`]）：空白とタブ、折り返しと続きの行の下げ、行番号、背景、合字の機能、
/// 和文の字の送り。
#[test]
fn code_block() {
    use crate::{CodeBlock, CodeLine, CodeStyle, DisplayItem, Fill, FontFeature, JaWidth};
    let Some(f) = fonts() else { return };
    let mut liga = text("fi");
    liga.style.features = vec![FontFeature::new(b"liga", 1)];
    let long = "    aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp";
    let style = CodeStyle {
        line_numbers: Some(9),
        background: Some(Fill::new(crate::Color::Gray(Scaled(65536 * 9 / 10)))),
        ja_width: JaWidth::Double,
        ..CodeStyle::default()
    };
    let code = CodeBlock::new(
        vec![
            CodeLine::text("\tx"),
            CodeLine::text(long),
            CodeLine::text("fi"),
            CodeLine::new(vec![liga]),
            CodeLine::text("日本"),
        ],
        Some("rust".into()),
        style,
    );
    let doc = Document {
        settings: settings(f.clone(), Direction::Yoko, 20),
        counters: vec![],
        blocks: vec![
            Block::Paragraph(para_of(vec![text("前")])),
            Block::Code(code),
            Block::Paragraph(para_of(vec![text("後")])),
        ],
        script_lang: None,
        spans: Vec::new(),
    };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let items: Vec<&DisplayItem> = l.pages.iter().flat_map(|p| p.all_items()).collect();
    let runs: Vec<&crate::GlyphRun> =
        items.iter().filter_map(|i| if let DisplayItem::Glyphs(r) = i { Some(r) } else { None }).collect();
    let texts: Vec<&str> = runs.iter().map(|r| r.text.trim_start_matches('\n')).collect();
    assert!(texts.iter().any(|t| t.contains("後")), "{texts:?}");
    // タブは 4 字の位置まで空白にし、行番号は桁をそろえる。
    assert!(texts.contains(&" 9     x"), "{texts:?}");
    // 長い行は折り返し、続きの行は行頭の空白（4 字）と行番号の分だけ下げる。
    let run_of = |t: &str| *runs.iter().find(|r| r.text.trim_start_matches('\n').starts_with(t)).expect(t);
    let first = run_of("10 ");
    let cont = run_of("iiii");
    assert!(cont.glyphs[0].y > first.glyphs[0].y);
    let column = (first.glyphs[3].x - first.glyphs[2].x).0;
    assert_eq!((cont.glyphs[0].x - first.glyphs[0].x).0, column * 7, "行番号 3 字と空白 4 字");
    // 合字は既定で切り、要素の機能で入れられる。
    let fi: Vec<usize> = runs.iter().filter(|r| r.text.ends_with(" fi")).map(|r| r.glyphs.len()).collect();
    assert_eq!(fi, vec![5, 4]);
    // 和文の字は欧文の 2 字分。
    let ja = run_of("日本");
    assert_eq!((ja.glyphs[1].x - ja.glyphs[0].x).0, column * 2);
    // 背景は一つの矩形（行ごとの矩形をつないだもの）。
    let fills: Vec<&crate::RuleItem> =
        items.iter().filter_map(|i| if let DisplayItem::Rule(r) = i { Some(r) } else { None }).collect();
    assert_eq!(fills.len(), 1, "{fills:?}");
    assert!(fills[0].rect.height > Sp(5 * 10 * 65536));
    // 縦組でも組める（背景は一つ、字はある）。
    let mut tate = doc.clone();
    tate.settings.direction = Direction::Tate;
    let l = Engine::new().layout(&tate, Mode::Preview { focus: None });
    let items: Vec<&DisplayItem> = l.pages.iter().flat_map(|p| p.all_items()).collect();
    assert_eq!(items.iter().filter(|i| matches!(i, DisplayItem::Rule(_))).count(), 1);
    assert!(items.iter().any(|i| matches!(i, DisplayItem::Glyphs(r) if r.text.contains("日本"))));
}

/// 本文の中の浮動体（[`crate::FloatArea::Here`]）：入ればその位置に、入らなければ次のページの天に置き、後ろの
/// 本文は先に流す。文書全体最適化では天地どちらでもよい浮動体として組み、診断を返す。
#[test]
fn here_float() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(200 * 65536), height: Sp(200 * 65536) },
        lines_per_page: 8,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(Direction::Yoko),
        columns: crate::Columns::default(),
    };
    let figure = |key: &str, lines| {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: key.into(), ..Default::default() },
            lines: crate::BlockLines::Lines(lines),
            length: None,
            align: Align::Center,
            float: Some(Float { area: FloatArea::Here, ..Float::default() }),
        })
    };
    let para = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    // 1 ページ 8 行：本文 1 行、2 行の図（入る：その位置）、本文 1 行、6 行の図（入らない：次のページの天）、本文。
    let blocks = vec![para("あ"), figure("a.png", 2), para("い"), figure("b.png", 6), para("う")];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let rect_of = |l: &crate::Layout, key: &str| {
        l.pages.iter().enumerate().find_map(|(n, p)| {
            p.all_items().find_map(|i| match i {
                DisplayItem::Object(o) if o.key == key => Some((n, o.rect)),
                _ => None,
            })
        })
    };
    let (pa, ra) = rect_of(&l, "a.png").expect("a.png がない");
    let (pb, rb) = rect_of(&l, "b.png").expect("b");
    let (_, _, ya, ..) = glyph_of(&l, "あ");
    let (pi, _, yi, ..) = glyph_of(&l, "い");
    let (pu, _, yu, ..) = glyph_of(&l, "う");
    // a は「あ」と「い」の間。b は次のページの天で、「う」は先に 1 ページ目に流す。
    assert_eq!((pa, pi), (0, 0));
    assert!(ya < ra.y && ra.y + ra.height < yi, "{ya:?} {ra:?} {yi:?}");
    assert_eq!((pb, pu), (1, 0));
    assert!(yu > yi);
    let _ = rb;
    let l = Engine::new().layout(&doc, Mode::Compile);
    assert!(l.diagnostics.iter().any(|d| matches!(d.message, crate::Message::HereFloatInCompile)));
}

/// 表の試験の文書：列 `cols`（そろえ）、ヘッダー行 `head`、本体の行 `body`（どれも字だけのこま）。
fn table_doc(s: Settings, head: &[&str], body: &[&[&str]], style: impl FnOnce(&mut crate::Table)) -> Document {
    use crate::{Table, TableCell, TableColumn, TableRow};
    let row =
        |cells: &[&str]| TableRow::new(cells.iter().map(|t| TableCell::paragraph(para_of(vec![text(t)]))).collect());
    let columns = head.iter().map(|_| TableColumn::default()).collect();
    let mut t = Table::new(columns, vec![row(head)], vec![body.iter().map(|r| row(r)).collect()]);
    style(&mut t);
    let blocks = vec![
        Block::Paragraph(para_of(vec![text("前")])),
        Block::Table(Box::new(t)),
        Block::Paragraph(para_of(vec![text("後")])),
    ];
    Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() }
}

fn paged(s: &mut Settings, direction: Direction, lines: u32) {
    s.page.mode = PageMode::Paged {
        paper: crate::PaperSize { width: Sp(500 * 65536), height: Sp(500 * 65536) },
        lines_per_page: lines,
        head: Sp(10 * 65536),
        gutter: Sp(10 * 65536),
        pagination: crate::Pagination::for_direction(direction),
        columns: crate::Columns::default(),
    };
}

/// ページの罫（`Rule`）の矩形。
fn rules_of(l: &crate::Layout, page: usize) -> Vec<crate::Rect> {
    l.pages[page]
        .all_items()
        .filter_map(|i| if let crate::DisplayItem::Rule(r) = i { Some(r.rect) } else { None })
        .collect()
}

#[test]
fn table_yoko() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"], &["三", "四"]], |_| {});
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, xa, ya, size, _) = glyph_of(&l, "甲");
    let (_, xb, yb, ..) = glyph_of(&l, "乙");
    let (_, x1, y1, ..) = glyph_of(&l, "一");
    let (_, x3, y3, ..) = glyph_of(&l, "三");
    let (_, _, y_before, ..) = glyph_of(&l, "前");
    let (_, _, y_after, ..) = glyph_of(&l, "後");
    // 表の字は本文の 8/9。列は左から右、行は上から下。表は本文の間。
    assert_eq!(size, Sp(10 * 65536).scale(Scaled(65536 * 8 / 9)));
    assert!(xa < xb && ya == yb, "{xa:?} {xb:?}");
    assert!(x1 == xa && x3 == xa && ya < y1 && y1 < y3);
    assert!(y_before < ya && y3 < y_after);
    // 罫：表の上（中細罫）・ヘッダーの後ろ・表の下（表罫）の三本を、列ごとに引く。縦の罫はない。
    let rules = rules_of(&l, 0);
    assert_eq!(rules.len(), 6, "罫：{rules:?}");
    assert!(rules.iter().all(|r| r.width > r.height));
    let tops: Vec<Sp> = rules.iter().map(|r| r.y).collect();
    assert!(tops.iter().filter(|&&y| y < ya).count() == 2 && tops.iter().filter(|&&y| y > y3).count() == 2);
    assert!(rules.iter().any(|r| r.height == crate::table::RuleWeight::MEDIUM));
}

#[test]
fn table_tate() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Tate, 20);
    paged(&mut s, Direction::Tate, 20);
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"]], |t| t.style.rules = crate::TableRules::grid());
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, xa, ya, ..) = glyph_of(&l, "甲");
    let (_, xb, yb, ..) = glyph_of(&l, "乙");
    let (_, x1, y1, ..) = glyph_of(&l, "一");
    // 縦組の表：こまは上から下、行は右から左。
    assert!(xa == xb && ya < yb, "{xa:?} {ya:?} {xb:?} {yb:?}");
    assert!(x1 < xa && y1 == ya);
    // 格子の罫：横の罫 3 本 × 2 行、縦の罫 3 本 × 2 列（列の境ごと、行ごと）。
    let rules = rules_of(&l, 0);
    assert_eq!(rules.len(), 12, "{rules:?}");
}

#[test]
fn table_split_repeats_head() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 8);
    let rows: Vec<Vec<String>> =
        (0..12).map(|k| vec![if k == 11 { "終".into() } else { format!("行{k}") }, "値".into()]).collect();
    let rows: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
    let doc = table_doc(s, &["見出", "値"], &rows, |t| {
        // 本体の行を一行ずつのまとまりにする（分けてよい位置）。
        let body = std::mem::take(&mut t.body).concat();
        t.body = body.into_iter().map(|r| vec![r]).collect();
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (p_last, ..) = glyph_of(&l, "終");
    assert!(p_last >= 1, "分けて置く");
    // ヘッダー行は、後ろのページの先頭にも置く。
    let heads = |page: usize| {
        l.pages[page]
            .all_items()
            .filter(|i| matches!(i, crate::DisplayItem::Glyphs(r) if r.text.contains("見出")))
            .count()
    };
    for page in 0..=p_last {
        assert_eq!(heads(page), 1, "{page}");
    }
}

#[test]
fn table_split_tate_head_on_verso_only() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Tate, 10);
    paged(&mut s, Direction::Tate, 6);
    let rows: Vec<Vec<String>> = (0..30).map(|k| vec![if k == 29 { "終".into() } else { format!("{k}") }]).collect();
    let rows: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
    let doc = table_doc(s, &["見出"], &rows, |t| {
        let body = std::mem::take(&mut t.body).concat();
        t.body = body.into_iter().map(|r| vec![r]).collect();
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (p_last, ..) = glyph_of(&l, "終");
    assert!(p_last >= 2, "最後の行のページ {p_last}");
    let heads = |page: usize| {
        l.pages[page]
            .all_items()
            .filter(|i| matches!(i, crate::DisplayItem::Glyphs(r) if r.text.contains("見出")))
            .count()
    };
    // 最初のページ（1 ページ目、奇数）には表の始まり、偶数ページ（2 ページ目）の先頭には繰り返し、奇数ページには
    // 繰り返さない。
    assert_eq!(heads(0), 1);
    assert_eq!(heads(1), 1);
    assert_eq!(heads(2), 0);
}

#[test]
fn table_corner_and_char_align() {
    use crate::{CellAlign, Corner, TableCell};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["", "値"], &[&["甲", "1.5"], &["乙", "12.25"]], |t| {
        t.head[0].cells[0] = TableCell {
            corner: Some(Corner::new(para_of(vec![text("列")]), para_of(vec![text("行")]))),
            ..TableCell::new(vec![])
        };
        t.columns[1].align = CellAlign::Char('.');
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    // 隅のこま：列の見出しは右上、行の見出しは左下、間に斜めの線。
    let (_, xc, yc, ..) = glyph_of(&l, "列");
    let (_, xr, yr, ..) = glyph_of(&l, "行");
    assert!(xc > xr && yc < yr, "{xc:?} {yc:?} {xr:?} {yr:?}");
    let line = l.pages[0]
        .all_items()
        .find_map(|i| if let crate::DisplayItem::Line(x) = i { Some(*x) } else { None })
        .expect("斜めの線");
    // 線は二つの見出しの間を通る：「列」の左下は線より上、「行」の右上は線より下。
    let below = |(x, y): (Sp, Sp)| {
        let (dx, dy) = (line.to.0 - line.from.0, line.to.1 - line.from.1);
        i128::from((x - line.from.0).0) * i128::from(dy.0) - i128::from((y - line.from.1).0) * i128::from(dx.0) < 0
    };
    let size = Sp(10 * 65536).scale(Scaled(65536 * 8 / 9));
    assert!(!below((xc, yc + size.half())) && below((xr + size, yr - size.half())));
    // 小数点でそろえる。
    let dot = |t: &str| {
        l.pages[0]
            .all_items()
            .find_map(|i| match i {
                crate::DisplayItem::Glyphs(r) if r.text.contains(t) => {
                    let k = (0..r.glyphs.len()).find(|&k| r.glyph_text(k).starts_with('.'))?;
                    Some(r.glyphs[k].x)
                }
                _ => None,
            })
            .expect("小数点")
    };
    assert_eq!(dot("1.5"), dot("12.25"));
}

#[test]
fn table_other_direction_is_one_box() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"]], |t| t.style.direction = Some(Direction::Tate));
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, xa, ya, _, rot) = glyph_of(&l, "甲");
    let (_, xb, yb, ..) = glyph_of(&l, "乙");
    let (_, x1, ..) = glyph_of(&l, "一");
    let (_, _, y_before, ..) = glyph_of(&l, "前");
    let (_, _, y_after, ..) = glyph_of(&l, "後");
    // 横組の本文の中の縦組の表：こまは上から下、行は右から左。
    assert!(xa == xb && ya < yb && x1 < xa, "{xa:?} {ya:?} {xb:?} {yb:?} {x1:?}");
    assert!(y_before < ya && yb < y_after);
    let _ = rot;
}

#[test]
fn table_cell_notes_go_below_table() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let note = |t: &str| Inline {
        kind: InlineKind::Note(crate::Note { kind: crate::NoteKind::Footnote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"], &["三", "四"]], |t| {
        t.body[0][0].cells[0] = crate::TableCell::paragraph(para_of(vec![text("一"), note("首")]));
        t.body[0][1].cells[0] = crate::TableCell::paragraph(para_of(vec![text("三"), note("港")]));
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (p1, x1, y1, ..) = glyph_of(&l, "首");
    let (_, x2, y2, size, _) = glyph_of(&l, "港");
    let (_, xa, ..) = glyph_of(&l, "甲");
    let (_, _, y3, ..) = glyph_of(&l, "三");
    let (_, _, y_after, ..) = glyph_of(&l, "後");
    // 表の注は表の下に、表の注の字の大きさ（本文の 7/9）で、表の左の端から番号をぶら下げて並ぶ。
    assert_eq!(p1, 0);
    assert_eq!(size, Sp(10 * 65536).scale(Scaled(65536 * 7 / 9)));
    assert!(y3 < y1 && y1 < y2 && y2 < y_after, "{y3:?} {y1:?} {y2:?} {y_after:?}");
    assert!(x1 == x2 && x1 > xa, "{x1:?} {x2:?} {xa:?}");
    // 合印と注の番号は表ごとに 1 から（横組の既定は `1)`）。脚注の領域には置かない。
    let texts: Vec<String> = l.pages[0]
        .all_items()
        .filter_map(|i| if let crate::DisplayItem::Glyphs(g) = i { Some(g.text.clone()) } else { None })
        .collect();
    let count = |c: char| texts.iter().filter(|t| t.trim_start().starts_with(c)).count();
    assert_eq!((count('1'), count('2')), (2, 2), "{texts:?}");
}

#[test]
fn table_nested() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let note = |t: &str| Inline {
        kind: InlineKind::Note(crate::Note { kind: crate::NoteKind::Footnote, body: vec![para_of(vec![text(t)])] }),
        source: SourceSpan::default(),
        style: Default::default(),
    };
    let inner = |direction| {
        let mut t = crate::Table::new(
            vec![crate::TableColumn::default()],
            vec![crate::TableRow::new(vec![crate::TableCell::paragraph(para_of(vec![text("内")]))])],
            vec![vec![crate::TableRow::new(vec![crate::TableCell::paragraph(para_of(vec![text("芯"), note("核")]))])]],
        );
        t.style.direction = direction;
        Block::Table(Box::new(t))
    };
    let doc = table_doc(s.clone(), &["甲", "乙"], &[&["一", "二"]], |t| {
        t.body[0][0].cells[1] =
            crate::TableCell::new(vec![Block::Paragraph(para_of(vec![text("外"), note("殻")])), inner(None)]);
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (_, xb, yb, ..) = glyph_of(&l, "乙");
    let (_, x1, y1, ..) = glyph_of(&l, "一");
    let (_, xo, yo, ..) = glyph_of(&l, "外");
    let (_, xi, yi, ..) = glyph_of(&l, "内");
    let (_, xc, yc, ..) = glyph_of(&l, "芯");
    let (_, _, y_after, ..) = glyph_of(&l, "後");
    // 入れ子の表はこまの中の段落の後ろに、こまの中身の始まりから置く（入れ子の表のこまの余白の分だけ下げる）。
    let size = Sp(10 * 65536).scale(Scaled(65536 * 8 / 9));
    assert!(xo == xb && xi == xc && xi - xb == size.half() && x1 < xb, "{xb:?} {xo:?} {xi:?} {xc:?}");
    // 同じ行の「一」は、行の高さの中央（入れ子の表の高さまで広がる）。
    assert!(yb < yo && yo < yi && yi < yc && yc < y_after, "{yo:?} {yi:?} {yc:?}");
    assert!(yo < y1 && y1 < yc, "{y1:?}");
    // 入れ子の表の注も、外の表の注として通して数え、外の表の下に置く。
    let (_, x_shell, y_shell, ..) = glyph_of(&l, "殻");
    let (_, x_core, y_core, ..) = glyph_of(&l, "核");
    assert!(x_shell == x_core && yc < y_shell && y_shell < y_core && y_core < y_after);
    let texts: Vec<String> = l.pages[0]
        .all_items()
        .filter_map(|i| if let crate::DisplayItem::Glyphs(g) = i { Some(g.text.clone()) } else { None })
        .collect();
    let count = |c: char| texts.iter().filter(|t| t.trim_start().starts_with(c)).count();
    assert_eq!((count('1'), count('2')), (2, 2), "{texts:?}");
    // 入れ子の表の罫（上・ヘッダーの後ろ・下）も引く：外の表の 6 本に 3 本足す。
    assert_eq!(rules_of(&l, 0).len(), 9);
    // こまと組方向の違う表は置かない。
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"]], |t| {
        t.body[0][0].cells[1] = crate::TableCell::new(vec![inner(Some(Direction::Tate))]);
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.iter().any(|d| d.message == crate::Message::NestedTableDirection));
}

/// 回り込む浮動体の表は、本文が避ける側（行末の側）に寄せる。
#[test]
fn table_wrap_float_goes_to_wrap_side() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let mut doc = table_doc(s, &["甲", "乙"], &[&["一", "二"]], |t| {
        t.placement = crate::TablePlacement::Float(crate::Float {
            area: crate::FloatArea::Top,
            wrap: Some(crate::WrapSide::Right),
            ..crate::Float::default()
        });
    });
    doc.blocks.push(Block::Paragraph(para_of(vec![text(&"本".repeat(1500))])));
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let page = (0..l.pages.len()).find(|&p| !rules_of(&l, p).is_empty()).expect("罫");
    let measure = Sp(300 * 65536);
    let rules = rules_of(&l, page);
    let left = rules.iter().map(|r| r.x).min().expect("罫");
    let right = rules.iter().map(|r| r.x + r.width).max().expect("罫");
    let runs: Vec<&crate::GlyphRun> = l.pages[page]
        .all_items()
        .filter_map(|i| match i {
            crate::DisplayItem::Glyphs(r) if r.text.contains('本') => Some(r),
            _ => None,
        })
        .collect();
    let x0 = runs.iter().filter_map(|r| r.glyphs.first().map(|g| g.x)).min().expect("本文");
    assert_eq!(right, x0 + measure, "行末にそろえる");
    // 回り込む行は表の手前で終わる。
    let ends: Vec<Sp> = runs.iter().filter_map(|r| r.glyphs.iter().map(|g| g.x).max()).collect();
    assert!(ends.iter().any(|&e| e < left), "{ends:?} {left:?}");
}

/// 空の段にも入らない表の部分は、そのまま置いて診断を返す。
#[test]
fn table_taller_than_column_is_reported() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 4);
    // 8 行の段落のこまの行は、4 行の段に入らない。
    let doc = table_doc(s, &["見出"], &[&["一"]], |t| {
        t.body[0][0].cells[0] =
            crate::TableCell::new((0..8).map(|_| Block::Paragraph(para_of(vec![text("一")]))).collect());
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(
        l.diagnostics
            .iter()
            .any(|d| matches!(d.message, crate::Message::TableTooTall { overflow } if overflow > Sp::ZERO)),
        "{:?}",
        l.diagnostics
    );
}

/// 別の段に分けた後ろの部分の先頭の罫（表の前の罫に替えたもの）が太くても、こまの字に重ならない。
#[test]
fn table_split_top_rule_keeps_clear_of_cells() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 6);
    let rows: Vec<Vec<String>> = (0..12).map(|k| vec![if k == 11 { "終".into() } else { format!("行{k}") }]).collect();
    let rows: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
    let thick = Sp(12 * 65536);
    let doc = table_doc(s, &["見出"], &rows, |t| {
        t.head.clear();
        let body = std::mem::take(&mut t.body).concat();
        t.body = body.into_iter().map(|r| vec![r]).collect();
        t.style.rules.before = crate::TableRule::new(crate::RuleWeight::Width(crate::Length::Abs(thick)), None);
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let (p_last, ..) = glyph_of(&l, "終");
    assert!(p_last >= 1);
    for page in 1..=p_last {
        let top = rules_of(&l, page).into_iter().min_by_key(|r| r.y).expect("罫");
        assert_eq!(top.height, thick);
        let first = l.pages[page]
            .all_items()
            .filter_map(|i| match i {
                crate::DisplayItem::Glyphs(r) if r.text.contains('行') || r.text.contains('終') => {
                    r.glyphs.iter().map(|g| g.y - r.size.scale(Scaled(65536 * 88 / 100))).min()
                }
                _ => None,
            })
            .min()
            .expect("字");
        assert!(top.y + top.height <= first, "{page}: {top:?} {first:?}");
    }
}

/// 小数点でそろえた列は、そろえた後の全体（小数点の前の最大と後ろの最大）が入る幅にする。
#[test]
fn table_char_align_widens_column() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["値"], &[&["123456.1"], &["1.123456"]], |t| {
        t.columns[0].align = crate::CellAlign::Char('.');
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let rules = rules_of(&l, 0);
    let (left, right) = (rules.iter().map(|r| r.x).min().unwrap(), rules.iter().map(|r| r.x + r.width).max().unwrap());
    for t in ["123456.1", "1.123456"] {
        let r = l.pages[0]
            .all_items()
            .find_map(|i| match i {
                crate::DisplayItem::Glyphs(r) if r.text.contains(t) => Some(r),
                _ => None,
            })
            .expect(t);
        let (first, last) = (r.glyphs.first().unwrap().x, r.glyphs.last().unwrap().x + r.size.half());
        assert!(left < first && last <= right, "{t}: {left:?} {first:?} {last:?} {right:?}");
    }
}

/// こまの中の図版のキャプションは、こまの段落として図版と一緒に置く。
#[test]
fn table_cell_object_caption() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["甲"], &[&["一"]], |t| {
        let object = crate::BlockObject {
            caption: Some(crate::Caption::new(para_of(vec![text("説明")]))),
            object: crate::Object { key: "c.png".into(), ..Default::default() },
            lines: crate::BlockLines::Lines(2),
            length: Some(crate::Length::Abs(Sp(40 * 65536))),
            align: crate::Align::Start,
            float: None,
        };
        t.body[0][0].cells[0] = crate::TableCell::new(vec![Block::Object(object)]);
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let rect = l.pages[0]
        .all_items()
        .find_map(|i| if let crate::DisplayItem::Object(o) = i { Some(o.rect) } else { None })
        .expect("図版");
    let (_, _, y, ..) = glyph_of(&l, "説");
    let (_, _, y_after, ..) = glyph_of(&l, "後");
    assert!(rect.y + rect.height < y && y < y_after, "{rect:?} {y:?}");
}

/// 行の合成が本体のまとまりをまたげば、まとまりの終わりで切って診断を返す。
#[test]
fn table_span_across_groups_is_reported() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 30);
    paged(&mut s, Direction::Yoko, 20);
    let doc = table_doc(s, &["甲", "乙"], &[&["一", "二"], &["三", "四"]], |t| {
        let body = std::mem::take(&mut t.body).concat();
        t.body = body.into_iter().map(|r| vec![r]).collect();
        t.body[0][0].cells[0].row_span = 2;
    });
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(
        l.diagnostics.iter().any(|d| d.message == crate::Message::TableSpanClipped { count: 1 }),
        "{:?}",
        l.diagnostics
    );
}

/// 行番号のないコードブロックの空行も、コードの一行分を取る。
#[test]
fn code_block_blank_line() {
    use crate::{CodeBlock, CodeLine, CodeStyle};
    let Some(f) = fonts() else { return };
    let layout = |lines: Vec<CodeLine>| {
        let doc = Document {
            settings: settings(f.clone(), Direction::Yoko, 20),
            counters: vec![],
            blocks: vec![Block::Code(CodeBlock::new(lines, None, CodeStyle::default()))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        glyph_of(&l, "b").2 - glyph_of(&l, "a").2
    };
    let tight = layout(vec![CodeLine::text("alpha"), CodeLine::text("beta")]);
    let blank = layout(vec![CodeLine::text("alpha"), CodeLine::text(""), CodeLine::text("beta")]);
    assert!(tight > Sp::ZERO);
    assert_eq!(blank, tight + tight);
}

/// 本文の中の浮動体は、前に置き待ちの全面の浮動体を追い越さない。
#[test]
fn here_float_waits_for_page_float() {
    use crate::display::DisplayItem;
    use crate::{Align, BlockObject, Float, FloatArea};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 10);
    paged(&mut s, Direction::Yoko, 8);
    let figure = |key: &str, area| {
        Block::Object(BlockObject {
            caption: None,
            object: crate::Object { key: key.into(), ..Default::default() },
            lines: crate::BlockLines::Lines(2),
            length: None,
            align: Align::Center,
            float: Some(Float { area, ..Float::default() }),
        })
    };
    let para = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    let blocks =
        vec![para("あ"), figure("p.png", FloatArea::Page), para("い"), figure("h.png", FloatArea::Here), para("う")];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let page_of = |key: &str| {
        l.pages
            .iter()
            .position(|p| p.all_items().any(|i| matches!(i, DisplayItem::Object(o) if o.key == key)))
            .expect(key)
    };
    assert!(page_of("p.png") < page_of("h.png"), "{} {}", page_of("p.png"), page_of("h.png"));
}

/// 回り込む行の行長は本文の字の大きさの整数倍にする（余りは図版との空き）：行長 200 pt、図版 65 pt と空き 10 pt
/// なら 120 pt（12 字）で、字間を空けない。
#[test]
fn wrap_line_length_is_whole_characters() {
    use crate::{Align, BlockObject, Float, FloatArea, WrapSide};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 20);
    let figure = Block::Object(BlockObject {
        caption: None,
        object: crate::Object { key: "w.png".into(), ..Default::default() },
        lines: crate::BlockLines::Lines(3),
        length: Some(crate::Length::Abs(Sp(65 * 65536))),
        align: Align::Start,
        float: Some(Float { area: FloatArea::Top, wrap: Some(WrapSide::Right), ..Float::default() }),
    });
    let blocks = vec![figure, Block::Paragraph(para_of(vec![text(&"本".repeat(100))]))];
    let doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    let lines: Vec<Vec<Sp>> = l.pages[0]
        .all_items()
        .filter_map(|i| match i {
            crate::DisplayItem::Glyphs(r) if r.text.contains('本') => Some(r.glyphs.iter().map(|g| g.x).collect()),
            _ => None,
        })
        .collect();
    let short = lines.iter().find(|xs| xs.len() == 12).expect("回り込む行");
    assert!(short.windows(2).all(|w| w[1] - w[0] == Sp(10 * 65536)), "{short:?}");
}

/// 単位記号（[`crate::TextRole::Unit`]）：前の数字との間は四分アキ。`break_before_unit` を切れば、数字と単位記号の
/// 間で改行しない。
#[test]
fn unit_symbols() {
    let Some(f) = fonts() else { return };
    let styled = |t: &str, role| Inline {
        kind: InlineKind::Text(t.into()),
        source: SourceSpan::default(),
        style: crate::InlineStyle { role, ..Default::default() },
    };
    let gap = |role| {
        let s = settings(f.clone(), Direction::Yoko, 20);
        let p = para_of(vec![text("重さは2"), styled("kg", role), text("です")]);
        let doc = Document {
            settings: s,
            counters: vec![],
            blocks: vec![Block::Paragraph(p)],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        glyph_of(&l, "k").1 - glyph_of(&l, "2").1
    };
    let plain = gap(crate::TextRole::Plain);
    let unit = gap(crate::TextRole::Unit);
    assert_eq!(unit - plain, Sp(10 * 65536 / 4), "四分アキ");
    // 行長 10 字：字下げ 1 字と「あ」8 字と「2」は入り、「kg」は入らない。
    let lines = |break_before_unit| {
        let mut s = settings(f.clone(), Direction::Yoko, 10);
        s.rules.break_before_unit = break_before_unit;
        let p = para_of(vec![text(&format!("{}2", "あ".repeat(8))), styled("kg", crate::TextRole::Unit), text("です")]);
        let doc = Document {
            settings: s,
            counters: vec![],
            blocks: vec![Block::Paragraph(p)],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        (glyph_of(&l, "2").2, glyph_of(&l, "k").2)
    };
    let (y2, yk) = lines(false);
    assert_eq!(y2, yk, "数字と単位記号を分けない");
    let (y2, yk) = lines(true);
    assert!(y2 < yk, "数字と単位記号の間で改行してよい");
}

/// 行末寄せの空き：後ろの字を行末にそろえ、ここでは改行しない（収まらなければ前の字と一緒に次の行へ）。
#[test]
fn fill_pushes_to_line_end() {
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let layout = |t: &str| {
        let mut s = settings(f.clone(), Direction::Yoko, 10);
        s.rules.indent = Length::Abs(Sp::ZERO);
        let p = para_of(vec![text(t), Inline::new(InlineKind::Fill, Default::default()), text("終")]);
        let doc = Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(p)],
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&doc, Mode::Preview { focus: None })
    };
    // 一行に収まる：「終」は行末（10 字目）。
    let l = layout("あい");
    let (a, end) = (glyph_of(&l, "あ"), glyph_of(&l, "終"));
    assert_eq!((end.1 - a.1, end.2), (Sp(90 * pt), a.2));
    // 行が満ちている：「終」は前の字と一緒に次の行の末尾。
    let l = layout("一二三四五六七八九十");
    let (one, ten, end) = (glyph_of(&l, "一"), glyph_of(&l, "十"), glyph_of(&l, "終"));
    assert_eq!(ten.2, end.2, "前の字と同じ行");
    assert!(ten.2 > one.2, "次の行");
    assert_eq!(end.1 - one.1, Sp(90 * pt));
}

/// カウンタの値の縦中横：縦組では、値の中の ASCII の英数字の並びを縦中横（立てた字）にする。指定がなければ
/// 縦組の欧文と同じに回す。
#[test]
fn counter_tate_chu_yoko() {
    use crate::display::Rotation;
    let Some(f) = fonts() else { return };
    let layout = |tcy: bool| {
        let s = settings(f.clone(), Direction::Tate, 20);
        let mut inlines: Vec<Inline> = (0..12)
            .map(|_| Inline::new(InlineKind::Step { counter: "c".into(), label: None }, Default::default()))
            .collect();
        inlines.push(text("図"));
        let counter = crate::CounterText { counter: "c".into(), format: "1".into(), text: None, tcy };
        inlines.push(Inline::new(InlineKind::Counter(counter), Default::default()));
        let doc = Document {
            counters: vec![crate::CounterDef::new("c", None)],
            settings: s,
            blocks: vec![Block::Paragraph(para_of(inlines))],
            script_lang: None,
            spans: Vec::new(),
        };
        Engine::new().layout(&doc, Mode::Preview { focus: None })
    };
    let (zu, one) = {
        let l = layout(true);
        (glyph_of(&l, "図"), glyph_of(&l, "1"))
    };
    assert_eq!(one.4, Rotation::Upright, "縦中横は立てる");
    assert!(one.2 > zu.2, "図の下");
    assert_eq!(glyph_of(&layout(false), "1").4, Rotation::Clockwise90, "指定がなければ回す");
}

/// 引用の入れ子・囲み・区切り：入れ子の引用は字下げを足し、引用の中の区切りは引用の字下げの間の中央に置く。
/// 囲みは罫の内側に空きを取って中身を置き、ページで分かれたら、分かれたそれぞれを四辺の罫で閉じる。
#[test]
fn nested_quotes_frames_separators() {
    use crate::display::DisplayItem;
    let Some(f) = fonts() else { return };
    let pt = 65536;
    let zw2 = Length::Zw(Scaled(2 * 65536));
    let layout = |lines_per_page, blocks: Vec<Block>| {
        let mut s = settings(f.clone(), Direction::Yoko, 20);
        s.rules.indent = Length::Abs(Sp::ZERO);
        s.page.mode = PageMode::Paged {
            paper: crate::PaperSize { width: Sp(300 * pt), height: Sp(300 * pt) },
            lines_per_page,
            head: Sp(10 * pt),
            gutter: Sp(10 * pt),
            pagination: crate::Pagination::for_direction(Direction::Yoko),
            columns: crate::Columns::default(),
        };
        Engine::new().layout(
            &Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() },
            Mode::Preview { focus: None },
        )
    };
    let p = |t: &str| Block::Paragraph(para_of(vec![text(t)]));
    let rules = |l: &crate::Layout, page: usize| -> Vec<crate::Rect> {
        l.pages[page]
            .all_items()
            .filter_map(|i| if let DisplayItem::Rule(r) = i { Some(r.rect) } else { None })
            .collect()
    };

    // 入れ子：外の引用は 2 字、内の引用はさらに 2 字下げる。引用の中の区切り（10 字）は、引用の字下げの間の中央。
    let inner = Block::Quote(crate::Quote { blocks: vec![p("内")], start_indent: zw2, ..Default::default() });
    let sep = Block::Separator(crate::Separator::default());
    let outer = crate::Quote { blocks: vec![p("外"), inner, sep], start_indent: zw2, ..Default::default() };
    let l = layout(20, vec![p("本"), Block::Quote(outer)]);
    let (hon, soto, uchi) = (glyph_of(&l, "本"), glyph_of(&l, "外"), glyph_of(&l, "内"));
    assert_eq!((soto.1 - hon.1, uchi.1 - hon.1), (Sp(20 * pt), Sp(40 * pt)));
    let r = rules(&l, 0);
    assert_eq!(r.len(), 1, "区切りの罫");
    assert_eq!((r[0].x - hon.1, r[0].width), (Sp(20 * pt + 40 * pt), Sp(100 * pt)), "（180 − 100）/ 2 = 40");
    assert!(r[0].y > uchi.2, "内の後ろ");

    // 囲み：四辺の罫。中身は罫と空き（二分）の内側。後ろの本文は囲みの下の罫より後ろ。
    let framed = |paras: &[&str]| {
        Block::Quote(crate::Quote {
            blocks: paras.iter().map(|t| p(t)).collect(),
            frame: Some(crate::Frame::default()),
            ..Default::default()
        })
    };
    let l = layout(20, vec![p("本"), framed(&["囲"]), p("後")]);
    let (hon, kakoi, ato) = (glyph_of(&l, "本"), glyph_of(&l, "囲"), glyph_of(&l, "後"));
    let r = rules(&l, 0);
    assert_eq!(r.len(), 4, "{r:?}");
    let rule = Sp(18647);
    assert_eq!(kakoi.1 - hon.1, rule + Sp(5 * pt), "罫と空きの内側");
    let (top, bottom) = (r[0], r[1]);
    assert_eq!((top.x, top.width), (hon.1, Sp(200 * pt)), "行長いっぱい");
    assert!(top.y > hon.2 && top.y + rule < kakoi.2 - Sp(5 * pt), "上の罫は前の本文と中身の間");
    assert!(bottom.y > kakoi.2 && bottom.y + rule < ato.2 - Sp(5 * pt), "下の罫は中身と後ろの本文の間");

    // ページで分かれた囲み：どのページも四辺の罫で閉じ、そのページの中身を囲む。
    let many: Vec<String> = (0..12).map(|k| char::from_u32('あ' as u32 + k).unwrap().to_string()).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();
    let l = layout(5, vec![framed(&names)]);
    assert!(l.pages.len() >= 3, "{}", l.pages.len());
    for (k, page) in l.pages.iter().enumerate() {
        let r = rules(&l, k);
        assert_eq!(r.len(), 4, "ページ {k}");
        let (top, bottom) = (r[0], r[1]);
        let glyphs = page.all_items().filter_map(|i| if let DisplayItem::Glyphs(g) = i { Some(g) } else { None });
        for g in glyphs {
            for at in &g.glyphs {
                assert!(top.y + rule < at.y && at.y < bottom.y, "ページ {k} の字は囲みの中");
            }
        }
    }
}

/// 囲みの中の、分けてヘッダー行を繰り返す表：後ろのページの先頭では、囲みの罫と空きの分を取ってからヘッダー行と
/// 本体の行を置き、行どうしが重ならない。
#[test]
fn framed_table_split_keeps_rows_apart() {
    use crate::display::DisplayItem;
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 8);
    let rows: Vec<Vec<String>> = (0..12).map(|k| vec![format!("行{k}"), "値".into()]).collect();
    let rows: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
    let mut doc = table_doc(s, &["見出", "値"], &rows, |t| {
        let body = std::mem::take(&mut t.body).concat();
        t.body = body.into_iter().map(|r| vec![r]).collect();
    });
    let table = doc.blocks.remove(1);
    doc.blocks.insert(
        1,
        Block::Quote(crate::Quote { blocks: vec![table], frame: Some(crate::Frame::default()), ..Default::default() }),
    );
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
    assert!(l.pages.len() >= 2);
    // どの行の送りも同じ（罫の太さの差は 1 pt に収まる）。
    let mut pitches = Vec::new();
    for k in 0..l.pages.len() {
        // 一列目の字（「見出」と「行…」）の行の位置。
        let mut ys: Vec<Sp> = l.pages[k]
            .all_items()
            .filter_map(|i| match i {
                DisplayItem::Glyphs(g) if g.text.trim_start().starts_with('行') || g.text.contains("見出") => {
                    Some(g.glyphs[0].y)
                }
                _ => None,
            })
            .collect();
        ys.sort();
        ys.dedup();
        pitches.extend(ys.windows(2).map(|w| w[1] - w[0]));
        let frame_top = rules_of(&l, k).iter().map(|r| r.y).min().expect("囲みの罫");
        assert!(ys.first().is_none_or(|&y| y > frame_top), "ページ {k}");
    }
    let (lo, hi) = (pitches.iter().min().unwrap(), pitches.iter().max().unwrap());
    assert!(*hi - *lo <= Sp(65536), "行が重なる：{pitches:?}");
}

/// URL（`TextRole::Url`）：ハイフネーションをせず、The Chicago Manual of Style の位置（`//` の後ろ、`.`・`-`・`/`・
/// `_`・`?` の前、`=`・`&` の前後）で、ハイフンを足さずに分ける。
#[test]
fn url_breaks() {
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 9);
    s.rules.indent = Length::Abs(Sp::ZERO);
    let mut url = text("https://www.ex-ample.org/a_b?x=1&y=2");
    url.style.role = crate::TextRole::Url;
    let para = build(&s, &para_of(vec![url]));
    // https:// | www | .ex | -ample | .org | /a | _b | ?x | = | 1 | & | y | = | 2
    assert_eq!(para.units.len(), 14);
    assert!(para.seams.iter().all(|s| !s.hyphen && s.breakable), "ハイフンを足さない");
    // ふつうの字なら、語の中のハイフンの後ろとハイフネーションの位置でしか分けない。
    let plain = build(&s, &para_of(vec![text("https://www.ex-ample.org/a_b?x=1&y=2")]));
    assert!(plain.units.len() < 14);
}

/// 目次・索引を置いた試験の文書：目次、改ページ、見出し「甲」と本文（犬）、改ページ、見出し「乙」（階層 2）と本文
/// （犬・猫・Apple）、改ページ、索引。
fn contents_doc(f: FontSet, lines: u32) -> Document {
    use crate::{IndexEntry, IndexTerm, PageBreak};
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, lines);
    let entry = |key: &str, t: &str| {
        let path = vec![IndexTerm { key: key.into(), text: t.into() }];
        Inline::new(InlineKind::IndexEntry(IndexEntry { path }), SourceSpan::default())
    };
    let heading = |t: &str, level| {
        Block::Heading(crate::Heading { paragraph: para_of(vec![text(t)]), level, ..Default::default() })
    };
    let blocks = vec![
        Block::Contents(crate::Contents::default()),
        Block::PageBreak(PageBreak::Page),
        heading("甲", 1),
        Block::Paragraph(para_of(vec![entry("いぬ", "犬"), text("本文")])),
        Block::PageBreak(PageBreak::Page),
        heading("乙", 2),
        Block::Paragraph(para_of(vec![entry("ねこ", "猫"), entry("いぬ", "犬"), entry("", "Apple"), text("本文")])),
        Block::PageBreak(PageBreak::Page),
        Block::Index(crate::IndexSpec::default()),
    ];
    Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() }
}

/// ページの字を、空白とリーダー（…）を除いてつないだもの。
fn page_text(l: &crate::Layout, page: usize) -> String {
    l.pages[page]
        .all_items()
        .filter_map(|i| if let crate::DisplayItem::Glyphs(g) = i { Some(g.text.clone()) } else { None })
        .collect::<String>()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '…')
        .collect()
}

/// 目次と索引：目次は見出しとページ番号を、索引は読みの順にまとまりの見出しと重なりを除いたページ番号を置く。
#[test]
fn contents_and_index() {
    let Some(f) = fonts() else { return };
    let l = Engine::new().layout(&contents_doc(f, 10), Mode::Preview { focus: None });
    // 試験のフォントには太字がない（目次の階層 1 と索引のまとまりの見出しは太字）。
    let faces =
        |l: &crate::Layout| l.diagnostics.iter().all(|d| matches!(d.message, crate::Message::FaceMissing { .. }));
    assert!(faces(&l), "{:?}", l.diagnostics);
    assert_eq!(l.pages.len(), 4);
    let toc = page_text(&l, 0);
    assert_eq!(toc, "甲2乙3");
    let index = page_text(&l, 3);
    // 仮名（あ行の犬、な行の猫）の後ろに欧文。犬は 2 ページと 3 ページ。
    assert_eq!(index, "あ犬2,3な猫3AApple3");
}

/// 別ノンブル（[`Block::Folio`]）：次の要素のページから数え直す。本の中の位置と、数え方を別に持つノンブルは通し。
/// ページ参照・目次・索引は数え直した番号を使い、索引の範囲は数え直す所をまたがない。
#[test]
fn folio_switch() {
    use crate::{Folio, FolioMark, FolioOrder, FolioPosition, FolioStyle, IndexEntry, IndexTerm, Numbering, PageRef};
    let Some(f) = fonts() else { return };
    let mut s = settings(f, Direction::Yoko, 20);
    paged(&mut s, Direction::Yoko, 10);
    let PageMode::Paged { pagination, .. } = &mut s.page.mode else { unreachable!() };
    pagination.folio.style = FolioStyle::RomanLower;
    let through = FolioMark { numbering: Some(Numbering::default()), ..FolioMark::new(FolioPosition::CenterTop) };
    pagination.folio_marks = vec![FolioMark::new(FolioPosition::CenterBottom), through];
    let entry = || {
        let path = vec![IndexTerm { key: "いぬ".into(), text: "犬".into() }];
        Inline::new(InlineKind::IndexEntry(IndexEntry { path }), SourceSpan::default())
    };
    let page = |t: &str| [Block::Paragraph(para_of(vec![entry(), text(t)])), Block::PageBreak(crate::PageBreak::Page)];
    let anchor = Inline::new(InlineKind::Anchor("先".into()), SourceSpan::default());
    let reference = InlineKind::PageRef(PageRef {
        name: "先".into(),
        format: None,
        text: None,
        tcy: false,
        width: Length::Zw(Scaled(2 * 65536)),
        align: crate::LabelAlign::End,
    });
    let mut blocks: Vec<Block> = ["甲", "乙", "丙"].into_iter().flat_map(page).collect();
    // 同じページで二度変えれば後のもの。
    blocks.push(Block::Folio(Numbering { start: 9, ..Numbering::default() }));
    blocks.push(Block::Folio(Numbering::default()));
    blocks.extend(["丁", "戊", "己"].into_iter().flat_map(page));
    blocks.push(Block::Paragraph(para_of(vec![anchor, text("参"), inline(reference)])));
    blocks.push(Block::PageBreak(crate::PageBreak::Page));
    blocks.push(Block::Folio(Numbering { start: 2, order: FolioOrder::Descending, ..Numbering::default() }));
    blocks.push(Block::Index(crate::IndexSpec::default()));
    let mut doc = Document { counters: vec![], settings: s, blocks, script_lang: None, spans: Vec::new() };
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    let folios: Vec<String> = l.pages.iter().map(|p| p.folio.map_or("-".into(), Folio::label)).collect();
    assert_eq!(folios, ["i", "ii", "iii", "1", "2", "3", "4", "2"]);
    let places: Vec<u32> = l.pages.iter().map(|p| p.place.unwrap().number).collect();
    assert_eq!(places, [1, 2, 3, 4, 5, 6, 7, 8]);
    let decor = |p: usize| -> Vec<&str> {
        l.pages[p]
            .decorations
            .iter()
            .filter_map(|i| if let crate::DisplayItem::Glyphs(g) = i { Some(g.text.trim()) } else { None })
            .collect()
    };
    assert_eq!((decor(2), decor(3)), (vec!["iii", "3"], vec!["1", "4"]));
    assert!(page_text(&l, 6).contains("参4"), "{}", page_text(&l, 6));
    assert!(page_text(&l, 7).contains("犬i–iii,1–3"), "{}", page_text(&l, 7));

    // ページなしのモードでは何もしない。
    doc.settings.page.mode = PageMode::Unpaged;
    let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
    assert!(l.pages.iter().all(|p| p.folio.is_none()));
}

/// 目次・索引の作り方の差し替え（[`crate::Generate`]）：差し替えた方だけを使い、ほかは既定のまま。
#[test]
fn generate_callback() {
    struct Count;
    impl crate::Generate for Count {
        fn index(&self, _: &crate::IndexSpec, entries: &[crate::IndexItem], _: &Settings) -> Vec<Block> {
            vec![Block::Paragraph(para_of(vec![text(&format!("項目数{}", entries.len()))]))]
        }
    }
    let Some(f) = fonts() else { return };
    let mut engine = Engine::new();
    engine.set_generate(Count);
    let l = engine.layout(&contents_doc(f, 10), Mode::Preview { focus: None });
    assert!(
        l.diagnostics.iter().all(|d| matches!(d.message, crate::Message::FaceMissing { .. })),
        "{:?}",
        l.diagnostics
    );
    assert!(page_text(&l, 0).contains("2乙"), "目次は既定");
    assert_eq!(page_text(&l, 3), "項目数4");
}

/// 読みの比べ方：濁音・小書き・長音・片仮名を一段目でそろえ（「きっと」は「きつと」として「きつね」の前）、二段目で
/// 清音・濁音の順。まとまりは行の頭。
#[test]
fn index_reading_order() {
    use crate::{IndexTerm, index_group, index_order};
    let t = |k: &str| IndexTerm { key: k.into(), text: k.into() };
    let mut v =
        vec![t("ばす"), t("はす"), t("パス"), t("カード"), t("かあど"), t("きっと"), t("きつね"), t("Zeta"), t("1番")];
    v.sort_by(|a, b| index_order(a, b, false));
    let order: Vec<&str> = v.iter().map(|x| x.text.as_str()).collect();
    assert_eq!(order, ["1番", "かあど", "カード", "きっと", "きつね", "はす", "ばす", "パス", "Zeta"]);
    assert_eq!(
        ["きつね", "ぱす", "ヨット", "zeta", "1番"].map(|k| index_group(&t(k))),
        ["か", "は", "や", "Z", "記号・数字"].map(String::from)
    );
}

/// 行番号：本文の行を 5 行ごとに、横組は行の左に、縦組は行の上に置く。ページごとに数え直す。
#[test]
fn line_numbers() {
    let Some(f) = fonts() else { return };
    for direction in [Direction::Yoko, Direction::Tate] {
        let mut s = settings(f.clone(), direction, 4);
        paged(&mut s, direction, 12);
        s.rules.indent = Length::Abs(Sp::ZERO);
        if let PageMode::Paged { pagination, .. } = &mut s.page.mode {
            pagination.line_numbers = Some(crate::LineNumbers::default());
        }
        // 4 字ずつの 16 行：12 行のページと 4 行のページ。
        let body = "あいうえ".repeat(16);
        let doc = Document {
            counters: vec![],
            settings: s,
            blocks: vec![Block::Paragraph(para_of(vec![text(&body)]))],
            script_lang: None,
            spans: Vec::new(),
        };
        let l = Engine::new().layout(&doc, Mode::Preview { focus: None });
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        assert_eq!(l.pages.len(), 2);
        let numbers = |page: usize| -> Vec<(String, Sp, Sp)> {
            l.pages[page]
                .all_items()
                .filter_map(|i| match i {
                    crate::DisplayItem::Glyphs(g) if g.text.trim().chars().all(|c| c.is_ascii_digit()) => {
                        Some((g.text.trim().to_owned(), g.glyphs[0].x, g.glyphs[0].y))
                    }
                    _ => None,
                })
                .collect()
        };
        let first = numbers(0);
        let labels: Vec<&str> = first.iter().map(|n| n.0.as_str()).collect();
        assert_eq!(labels, ["5", "10"], "{direction:?}");
        assert!(numbers(1).is_empty(), "ページごとに数え直す（4 行）");
        // 本文の字の位置と比べる：横組は左、縦組は上。
        let body_glyph = l.pages[0]
            .all_items()
            .find_map(|i| match i {
                crate::DisplayItem::Glyphs(g) if g.text.contains('あ') => Some((g.glyphs[0].x, g.glyphs[0].y)),
                _ => None,
            })
            .expect("本文");
        match direction {
            Direction::Yoko => assert!(first.iter().all(|n| n.1 < body_glyph.0)),
            Direction::Tate => assert!(first.iter().all(|n| n.2 < body_glyph.1 - Sp(5 * 65536))),
        }
    }
}

#[derive(Clone, Default)]
struct TestFormulas(std::sync::Arc<std::sync::Mutex<Vec<Sp>>>);

fn pt(n: i64) -> Sp {
    Sp(n * Sp::PT.0)
}

impl crate::Formulas for TestFormulas {
    fn layout(&self, source: &str, cx: &crate::FormulaContext<'_>) -> Result<crate::FormulaLayout, String> {
        self.0.lock().unwrap().push(cx.size);
        if source == "error" {
            return Err("失敗".into());
        }
        Ok(crate::FormulaLayout {
            width: pt(20),
            ascent: if source == "tall" { pt(20) } else { pt(8) },
            descent: pt(3),
            items: vec![
                crate::FormulaItem::Glyph { id: 1, x: Sp::ZERO, y: Sp::ZERO, size: cx.size, fill: None },
                crate::FormulaItem::Rule {
                    rect: crate::Rect { x: pt(2), y: pt(-3), width: pt(10), height: pt(1) },
                    fill: Some(crate::Fill::new(crate::Color::Gray(Scaled::ONE))),
                },
            ],
            problems: vec![],
        })
    }
}

fn formula(source: &str) -> Inline {
    Inline::new(
        InlineKind::Formula(crate::Formula { source: source.into(), alt: "alt".into(), ..Default::default() }),
        SourceSpan::default(),
    )
}

fn formula_doc(direction: Direction, inlines: Vec<Inline>) -> Option<Document> {
    let mut f = fonts()?;
    f.math = Some(f.latin.clone());
    Some(Document {
        settings: settings(f, direction, 30),
        blocks: vec![Block::Paragraph(para_of(inlines))],
        counters: vec![],
        script_lang: None,
        spans: vec![],
    })
}

#[test]
fn formula_heading_size() {
    let Some(mut doc) = formula_doc(Direction::Yoko, vec![]) else { return };
    doc.blocks[0] = Block::Heading(crate::Heading {
        paragraph: para_of(vec![formula("x")]),
        size: Scaled(98304),
        lines: 2,
        level: 1,
        ..Default::default()
    });
    let calls = TestFormulas::default();
    let mut engine = Engine::new();
    engine.set_formulas(calls.clone());
    engine.layout(&doc, Mode::Preview { focus: None });
    assert_eq!(*calls.0.lock().unwrap(), [pt(15)]);
}

#[test]
fn formula_fallback() {
    for (composer, font, message) in [
        (false, true, crate::Message::FormulaUnavailable),
        (true, false, crate::Message::FormulaUnavailable),
        (true, true, crate::Message::FormulaFailed { why: "失敗".into() }),
    ] {
        let Some(mut doc) = formula_doc(Direction::Yoko, vec![formula("error")]) else { return };
        if !font {
            doc.settings.fonts.math = None;
        }
        let mut engine = Engine::new();
        if composer {
            engine.set_formulas(TestFormulas::default());
        }
        let l = engine.layout(&doc, Mode::Preview { focus: None });
        assert_eq!(page_text(&l, 0), "alt");
        assert_eq!(l.diagnostics.len(), 1);
        assert_eq!(l.diagnostics[0].message, message);
    }
}

#[test]
fn formula_reuse() {
    let Some(mut doc) = formula_doc(Direction::Yoko, vec![formula("x")]) else { return };
    let calls = TestFormulas::default();
    let mut engine = Engine::new();
    engine.set_formulas(calls.clone());
    let mode = Mode::Preview { focus: None };
    engine.layout(&doc, mode);
    engine.layout(&doc, mode);
    assert_eq!(calls.0.lock().unwrap().len(), 1);
    doc.blocks[0] = Block::Paragraph(para_of(vec![formula("y")]));
    engine.layout(&doc, mode);
    assert_eq!(calls.0.lock().unwrap().len(), 2);
}

#[cfg(feature = "cache")]
#[test]
fn formula_cache_round_trip() {
    let Some(doc) = formula_doc(Direction::Yoko, vec![formula("x")]) else { return };
    let calls = TestFormulas::default();
    let mut first = Engine::new();
    first.set_formulas(calls.clone());
    let mode = Mode::Preview { focus: None };
    let expected = first.layout(&doc, mode);
    let mut bytes = Vec::new();
    first.save_cache(&mut bytes).unwrap();
    let mut second = Engine::new();
    second.set_formulas(calls.clone());
    assert!(second.load_cache(bytes.as_slice()).unwrap());
    assert_eq!(second.layout(&doc, mode), expected);
    assert_eq!(calls.0.lock().unwrap().len(), 1);
}

#[test]
fn formula_spacing() {
    let Some(doc) = formula_doc(Direction::Yoko, vec![]) else { return };
    let gaps = |middle| {
        let p = para_of(vec![text("漢"), middle, text("字")]);
        let para = build_with_formulas(&doc.settings, &p, Some(&TestFormulas::default()));
        assert!(para.problems.is_empty());
        let gap = |s: &para::Seam| para.glue(s.mid).natural + s.mid.kern;
        [gap(para.seams.first().unwrap()), gap(para.seams.last().unwrap())]
    };
    assert_eq!(gaps(formula("x")), gaps(text("word")));
}

fn formula_layout(direction: Direction) -> Option<crate::Layout> {
    let mut f = formula("x");
    f.style.fill = Some(crate::Fill::new(crate::Color::Gray(Scaled(32768))));
    let doc = formula_doc(direction, vec![text("abc"), f, text("字")])?;
    let mut engine = Engine::new();
    engine.set_formulas(TestFormulas::default());
    Some(engine.layout(&doc, Mode::Preview { focus: None }))
}

#[test]
fn formula_coordinates() {
    use crate::{DisplayItem, Rect, Rotation, RunRole};
    for direction in [Direction::Yoko, Direction::Tate] {
        let Some(l) = formula_layout(direction) else { return };
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let page = &l.pages[0];
        let latin = page
            .all_items()
            .find_map(|i| match i {
                DisplayItem::Glyphs(r) if r.text.contains("abc") => Some(r.glyphs[0]),
                _ => None,
            })
            .unwrap();
        let f = page
            .all_items()
            .find_map(|i| match i {
                DisplayItem::Formula(f) => Some(f),
                _ => None,
            })
            .unwrap();
        let [DisplayItem::Glyphs(r), DisplayItem::Rule(rule)] = &f.items[..] else { panic!() };
        assert_eq!(r.role, RunRole::Formula);
        assert!(r.text.is_empty());
        let g = r.glyphs[0];
        match direction {
            Direction::Yoko => {
                assert_eq!(r.rotation, Rotation::Upright);
                assert_eq!(g.y, latin.y);
                assert_eq!(rule.rect, Rect { x: g.x + pt(2), y: g.y - pt(3), width: pt(10), height: pt(1) });
                assert_eq!(f.rect, Rect { x: g.x, y: g.y - pt(8), width: pt(20), height: pt(11) });
            }
            Direction::Tate => {
                assert_eq!(r.rotation, Rotation::Clockwise90);
                assert_eq!(g.x, latin.x);
                assert_eq!(rule.rect, Rect { x: g.x + pt(2), y: g.y + pt(2), width: pt(1), height: pt(10) });
                assert_eq!(f.rect, Rect { x: g.x - pt(3), y: g.y, width: pt(11), height: pt(20) });
            }
        }
    }
}

#[test]
fn formula_primitives() {
    use crate::DisplayItem;
    let Some(l) = formula_layout(Direction::Yoko) else { return };
    let page = &l.pages[0];
    let mut it = page.primitives();
    let mut found = false;
    for item in page.all_items() {
        if let DisplayItem::Formula(f) = item {
            found = true;
            let [DisplayItem::Glyphs(r), DisplayItem::Rule(rule)] = &f.items[..] else { panic!() };
            assert_eq!(l.colors[r.fill.unwrap().color.0 as usize].canon, crate::Color::Gray(Scaled(32768)));
            assert_eq!(l.colors[rule.fill.unwrap().color.0 as usize].canon, crate::Color::Gray(Scaled::ONE));
            for child in &f.items {
                assert_eq!(it.next(), Some(child));
            }
        } else {
            assert_eq!(it.next(), Some(item));
        }
    }
    assert!(found && it.next().is_none());
}

#[test]
fn formula_line_count() {
    for direction in [Direction::Yoko, Direction::Tate] {
        let Some(mut doc) = formula_doc(direction, vec![]) else { return };
        let mut engine = Engine::new();
        engine.set_formulas(TestFormulas::default());
        let expr =
            |lines| inline(InlineKind::Formula(crate::Formula { source: "tall".into(), lines, ..Default::default() }));
        let at = |l: &crate::Layout, ch| {
            let (_, x, y, ..) = glyph_of(l, ch);
            if direction == Direction::Yoko { y } else { -x }
        };
        for n in [1, 2, 3] {
            doc.blocks = vec![
                Block::Paragraph(para_of(vec![text("前")])),
                Block::Paragraph(para_of(vec![text("中"), expr(Some(n)), expr(None)])),
                Block::Paragraph(para_of(vec![text("後")])),
            ];
            let layout = engine.layout(&doc, Mode::Preview { focus: None });
            let pitch = Sp(pt(35).0 / 2);
            let span = Sp(pitch.0 * (i64::from(n) + 1));
            assert_eq!(at(&layout, "中") - at(&layout, "前"), span.half());
            assert_eq!(at(&layout, "後") - at(&layout, "前"), span);
            assert_eq!(layout.diagnostics.len(), if n == 1 { 2 } else { 0 }, "{:?}", layout.diagnostics);
        }
    }
}

/// 縦書きの字形の印（`GlyphRun::vertical`）は、縦組の和文とルビだけに付く。縦中横・倒した欧文・横組には付かない。
#[test]
fn vertical_runs() {
    let Some(fonts) = fonts() else { return };
    let ruby =
        inline(InlineKind::Ruby(Ruby::new(RubyKind::Group { base: "山茶花".into(), ruby: "さざんか".into() })));
    for (direction, expected) in [(Direction::Tate, true), (Direction::Yoko, false)] {
        let tcy = Inline::new(InlineKind::TateChuYoko(vec![crate::TcyPart::Text("12".into())]), Default::default());
        let p = para_of(vec![text("縦組"), ruby.clone(), tcy, text("word")]);
        let doc = Document {
            counters: vec![],
            settings: settings(fonts.clone(), direction, 20),
            blocks: vec![Block::Paragraph(p)],
            script_lang: None,
            spans: Vec::new(),
        };
        let layout = Engine::new().layout(&doc, Mode::Preview { focus: None });
        let run = |t: &str| {
            let mut runs = layout.pages[0]
                .items
                .iter()
                .filter_map(|i| if let crate::DisplayItem::Glyphs(r) = i { Some(r) } else { None });
            runs.find(|r| r.text.contains(t)).unwrap_or_else(|| panic!("{t}")).vertical
        };
        assert_eq!([run("縦組"), run("さざんか"), run("12"), run("word")], [expected, expected, false, false]);
    }
}
