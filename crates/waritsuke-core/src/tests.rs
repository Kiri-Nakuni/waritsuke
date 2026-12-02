//! 組版の全体を通す試験。和文のフォントは `WARITSUKE_TEST_JA_FONT`（既定は TeX Live の原ノ味明朝）、
//! 欧文のフォントは `WARITSUKE_TEST_LATIN_FONT`（既定は TeX Live の TeX Gyre Termes）。なければ飛ばす。

use crate::doc::{Block, Document, Inline, InlineKind, Paragraph, Ruby, RubyPair, SourceSpan};
use crate::engine::{Engine, Mode};
use crate::font::FontData;
use crate::jlreq::{self, Class, KinsokuLevel};
use crate::length::{Length, Scaled, Sp};
use crate::line::{self, Method};
use crate::para::{self, Ctx, Para};
use crate::settings::{Direction, FontSet, Lang, LineSpacing, PageMode, PageSpec, Rules, Settings};
use crate::shape::Face;

fn font(var: &str, default: &str) -> Option<FontData> {
    let path = std::env::var(var).unwrap_or_else(|_| default.into());
    std::fs::read(path).ok().map(FontData::new)
}

fn fonts() -> Option<FontSet> {
    let tl = "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public";
    Some(FontSet {
        ja: font("WARITSUKE_TEST_JA_FONT", &format!("{tl}/haranoaji/HaranoAjiMincho-Regular.otf"))?,
        latin: font("WARITSUKE_TEST_LATIN_FONT", &format!("{tl}/tex-gyre/texgyretermes-regular.otf"))?,
    })
}

fn settings(fonts: FontSet, direction: Direction, chars: u32) -> Settings {
    Settings {
        lang: Lang::Ja,
        direction,
        fonts,
        font_size: Sp(10 * 65536),
        ja_font_scale: Scaled::ONE,
        page: PageSpec {
            mode: PageMode::Unpaged,
            chars_per_line: chars,
            line_spacing: LineSpacing::Pitch(Length::Zw(Scaled(65536 * 7 / 4))),
        },
        rules: Rules::default(),
    }
}

fn text(s: &str) -> Inline {
    Inline { kind: InlineKind::Text(s.into()), source: SourceSpan::default() }
}

fn para_of(inlines: Vec<Inline>) -> Paragraph {
    Paragraph { inlines }
}

/// 試験の段落の中間表現を作る。
fn build(s: &Settings, p: &Paragraph) -> Para {
    let ja = Face::load(&s.fonts.ja).unwrap();
    let latin = Face::load(&s.fonts.latin).unwrap();
    let cx = Ctx {
        ja: &ja,
        latin: &latin,
        direction: s.direction,
        ja_size: s.ja_font_size(),
        latin_size: s.font_size,
        rules: s.rules,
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
        kind: InlineKind::Ruby(Ruby::Group { base: base.into(), ruby: r.into() }),
        source: SourceSpan::default(),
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
        kind: InlineKind::Ruby(Ruby::Mono(vec![RubyPair { base: b.into(), ruby: r.into() }])),
        source: SourceSpan::default(),
    };
    // 「頁」に三字のルビ（1.5 em）：はみ出し 0.25 em ずつ。前の平仮名、後ろの漢字。
    let para = build(&s, &para_of(vec![text("の"), mono("頁", "ぺえじ"), text("数")]));
    assert_eq!(para.units[1].width, Sp(em.0 * 3 / 2));
    assert_eq!(para.seams[0].mid.kern, Sp(-em.0 / 4)); // 平仮名に掛ける
    assert_eq!(para.seams[1].mid.kern, Sp::ZERO); // 漢字には掛けない
}

/// 段落最適化の結果は、改行の位置の全ての組み合わせの中で費用が最小（小さな段落で全数探索と比べる）。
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
    let cost: Vec<Vec<Option<u64>>> = (0..n)
        .map(|i| (0..n).map(|j| if j < i { None } else { line::single_line_cost(&para, measure, i, j) }).collect())
        .collect();
    let mut start = 0;
    let mut best = 0;
    for &last in &ends {
        best += cost[start][last].expect("段落最適化の行は収まる");
        start = last + 1;
    }
    // 全数探索：箱 i からの残りの、改行の位置の全ての組み合わせの費用の最小。
    fn search(cost: &[Vec<Option<u64>>], start: usize) -> Option<u64> {
        let n = cost.len();
        if start == n {
            return Some(0);
        }
        (start..n).filter_map(|last| Some(cost[start][last]? + search(cost, last + 1)?)).min()
    }
    assert_eq!(Some(best), search(&cost, 0));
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
                kind: InlineKind::Ruby(Ruby::Group { base: "山茶花".into(), ruby: "さざんか".into() }),
                source,
            },
            1 => Inline {
                kind: InlineKind::Ruby(Ruby::Mono(vec![
                    RubyPair { base: "親".into(), ruby: "おや".into() },
                    RubyPair { base: "子".into(), ruby: "こ".into() },
                ])),
                source,
            },
            2 => Inline { kind: InlineKind::Kern(Length::Zw(Scaled(16384))), source },
            3 => Inline { kind: InlineKind::TateChuYoko(vec![crate::doc::TcyPart::Text("12".into())]), source },
            k => Inline { kind: InlineKind::Text(pieces[(k as usize) % pieces.len()].into()), source },
        }
    };
    for direction in [Direction::Tate, Direction::Yoko] {
        let mut doc = Document { settings: settings(f.clone(), direction, 12), blocks: vec![] };
        let mut engine = Engine::new();
        for step in 0..40 {
            // 編集：段落を足す・消す・段落の中に要素を足す。原稿の範囲もずらす。
            match next(3) {
                0 => {
                    let n = 1 + next(6);
                    let inlines = (0..n).map(|_| make_inline(next(12), step)).collect();
                    let at = next(doc.blocks.len() as u64 + 1) as usize;
                    doc.blocks.insert(at, Block::Paragraph(Paragraph { inlines }));
                }
                1 if !doc.blocks.is_empty() => {
                    let at = next(doc.blocks.len() as u64) as usize;
                    doc.blocks.remove(at);
                }
                _ if !doc.blocks.is_empty() => {
                    let at = next(doc.blocks.len() as u64) as usize;
                    let Block::Paragraph(p) = &mut doc.blocks[at];
                    let pos = next(p.inlines.len() as u64 + 1) as usize;
                    p.inlines.insert(pos, make_inline(next(12), step));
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
    };
    let doc = Document {
        settings: s.clone(),
        blocks: vec![Block::Paragraph(para_of(vec![text("本文"), wari, text("続き")]))],
    };
    let para = build(&s, &doc.blocks.iter().map(|Block::Paragraph(p)| p.clone()).next().unwrap());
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
