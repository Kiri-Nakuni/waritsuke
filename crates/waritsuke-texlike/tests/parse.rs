//! テスト用の記法の解析のテスト。

use waritsuke_core::{
    Binding, Block, Columns, Direction, DiscPart, Document, FolioMark, FolioOrder, FolioPosition, FolioStyle,
    InlineKind, Length, LineBreaking, LineSpacing, Numbering, PageMode, Pagination, PaperSize, Ruby, RubyKind,
    RubyPair, RubyPosition, Scaled, Sp, TcyPart,
};
use waritsuke_texlike::{FontSpec, Lang, ParseError, parse};

const FRONT: &str =
    "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = \"latin.otf\"\n---\n";

/// フォントの中身はテストに関係しないので、指定をそのまま中身にする（パスはパス、名前は `名前:太さ:italic`）。
fn doc(src: &str) -> Document {
    parse(src).unwrap().into_document(|f| Ok::<_, ()>(waritsuke_core::FontData::new(spec_bytes(f)))).unwrap()
}

fn spec_bytes(f: &FontSpec) -> Vec<u8> {
    match f {
        FontSpec::Path(p) => p.as_bytes().to_vec(),
        FontSpec::Name { name, weight, italic } => format!("{name}:{weight}:{italic}").into_bytes(),
    }
}

fn body(text: &str) -> Vec<Vec<InlineKind>> {
    doc(&format!("{FRONT}{text}"))
        .blocks
        .into_iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.inlines.into_iter().map(|i| i.kind).collect()),
            _ => None,
        })
        .collect()
}

fn paragraph(b: &Block) -> Option<&waritsuke_core::Paragraph> {
    match b {
        Block::Paragraph(p) => Some(p),
        _ => None,
    }
}

fn body_err(text: &str) -> Vec<ParseError> {
    parse(&format!("{FRONT}{text}")).unwrap_err()
}

fn t(s: &str) -> InlineKind {
    InlineKind::Text(s.into())
}

fn pairs(v: &[(&str, &str)]) -> Vec<RubyPair> {
    v.iter().map(|(b, r)| RubyPair { base: (*b).into(), ruby: (*r).into() }).collect()
}

#[test]
fn front_matter_full() {
    let src = "---\n# 注釈\nlang = en\ndirection = yoko\nfontsize = 13Q\njafontscale = 0.962216\n\
               paper = 105mm x 173mm\nlines = 16\nhead = 15mm\ngutter = 12mm\nbinding = right\nfirstpage = 2\nfolio = kanji\nfolioorder = descending\n\
               foliopos = foreedge-side-bottom, gutter-bottom\nfoliosize = 0.8\nfolioindent = 1zw\ncolumns = 2\ncolumngap = 1.5zw\nchars = 40\nleading = 0.75zw\nfocusbreak = optimal\n\
               jafont = ja.otf\nfont = latin.otf\n---\n本文";
    let d = doc(src);
    let s = &d.settings;
    assert_eq!(parse(src).unwrap().lang(), Lang::En);
    assert_eq!(s.direction, Direction::Yoko);
    assert_eq!(s.font_size, Sp(606020));
    assert_eq!(s.ja_font_scale, Scaled(63060));
    assert_eq!(s.ja_font_size(), Sp(606020).scale(Scaled(63060)));
    assert_eq!(
        s.page.mode,
        PageMode::Paged {
            paper: PaperSize { width: Sp(19579138), height: Sp(32258960) },
            lines_per_page: 16,
            head: Sp(2797019),   // TeX: 15mm
            gutter: Sp(2237615), // TeX: 12mm
            pagination: {
                let mut p = Pagination::for_direction(waritsuke_core::Direction::Tate);
                p.binding = Binding::Right;
                p.first_page = 2;
                p.folio = numbering(2, FolioStyle::Kanji, FolioOrder::Descending);
                p.folio_marks = [FolioPosition::ForeEdgeSideBottom, FolioPosition::GutterBottom]
                    .map(|p| {
                        let mut m = FolioMark::new(p);
                        m.size = Scaled(52429);
                        m.indent = Length::Zw(Scaled::ONE);
                        m
                    })
                    .to_vec();
                p
            },
            columns: Columns { count: 2, gap: Length::Zw(Scaled(65536 * 3 / 2)), balance: true },
        }
    );
    assert_eq!(s.page.chars_per_line, 40);
    assert_eq!(s.page.line_spacing, LineSpacing::Leading(Length::Zw(Scaled(49152))));
    assert_eq!(s.fonts.ja.bytes(), b"ja.otf");
    assert_eq!(s.fonts.latin.bytes(), b"latin.otf");
    assert_eq!(s.focus_breaking, LineBreaking::Optimal);
}

#[test]
fn front_matter_defaults() {
    let s = doc(&format!("{FRONT}本文")).settings;
    assert_eq!(parse(&format!("{FRONT}本文")).unwrap().lang(), Lang::Ja);
    assert_eq!(s.direction, Direction::Tate);
    assert_eq!(s.font_size, Sp(655360));
    assert_eq!(s.ja_font_scale, Scaled::ONE);
    assert_eq!(s.page.mode, PageMode::Unpaged);
    assert_eq!(s.focus_breaking, LineBreaking::Greedy);
}

#[test]
fn front_matter_errors() {
    assert!(parse("本文").is_err());
    assert!(parse("---\nchars = 40\n").is_err());
    let errs = parse("---\njafontsize = 10pt\nfoo = 1\nchars = 40\nchars = 41\n---\n").unwrap_err();
    // jafontsize、foo、chars の重複、baselineskip・jafont・font・paper・lines・head・gutter の欠落
    assert_eq!(errs.len(), 10, "{errs:#?}");
    let errs = parse(
        "---\nchars = 1\nbaselineskip = 1zw\nleading = 1zw\nmode = unpaged\npaper = 1mm x 1mm\njafont = a\nfont = b\n---\n",
    )
    .unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:#?}");
}

#[test]
fn paragraphs_and_whitespace() {
    assert_eq!(body("あい\nうえ\n\n  \nお"), vec![vec![t("あいうえ")], vec![t("お")]]);
    // 欧文の間の空白・改行は空白一つ。和文と欧文の間、和文と和文の間は無視。
    assert_eq!(body("This is\na pen"), vec![vec![t("This is a pen")]]);
    assert_eq!(body("日本語 English\n日本語"), vec![vec![t("日本語English日本語")]]);
    assert_eq!(body("和 文　全角"), vec![vec![t("和文　全角")]]);
    assert_eq!(body("\n\n\nあ\n\n\n"), vec![vec![t("あ")]]);
}

#[test]
fn escapes_and_space() {
    // `\\` の後ろの空白は、`\` と `a` がともに欧文なので残る。
    assert_eq!(body(r"\{\}\|\/\\ a|b/c"), vec![vec![t(r"{}|/\ a|b/c")]]);
    assert_eq!(body(r"日本語\ English"), vec![vec![t("日本語"), InlineKind::Space, t("English")]]);
    assert_eq!(body(r"a \kern{0.25zw} b"), vec![vec![t("a"), InlineKind::Kern(Length::Zw(Scaled(16384))), t("b")]]);
    assert_eq!(body(r"\kern{-1pt}"), vec![vec![InlineKind::Kern(Length::Abs(Sp(-65536)))]]); // 任意のハイフン。
    assert_eq!(body(r"type\-setting"), vec![vec![t("type\u{AD}setting")]]);
}

#[test]
fn ruby_kinds() {
    assert_eq!(
        body(r"\ruby{山茶花}{さざんか}"),
        vec![vec![InlineKind::Ruby(Ruby::new(RubyKind::Group {
            base: "山茶花".into(), ruby: "さざんか".into()
        }))]]
    );
    assert_eq!(
        body(r"\ruby{親子}{おや|こ}"),
        vec![vec![InlineKind::Ruby(Ruby::new(RubyKind::Mono(pairs(&[("親", "おや"), ("子", "こ")]))))]]
    );
    assert_eq!(
        body(r"\ruby{親子}{おや/こ}"),
        vec![vec![InlineKind::Ruby(Ruby::new(RubyKind::Jukugo(pairs(&[("親", "おや"), ("子", "こ")]))))]]
    );
    // IVS 付きの字は一字。
    assert_eq!(
        body("\\ruby{葛\u{E0100}城}{かつら|ぎ}"),
        vec![vec![InlineKind::Ruby(Ruby::new(RubyKind::Mono(pairs(&[("葛\u{E0100}", "かつら"), ("城", "ぎ")]))))]]
    );
    // エスケープした区切りは区切りでない。
    assert_eq!(
        body(r"\ruby{A}{x\|y}"),
        vec![vec![InlineKind::Ruby(Ruby::new(RubyKind::Group { base: "A".into(), ruby: "x|y".into() }))]]
    );
    // ルビの前後の空白も、両側の字で決める。
    assert_eq!(
        body(r"word \ruby{A}{a} word"),
        vec![vec![
            t("word "),
            InlineKind::Ruby(Ruby::new(RubyKind::Group { base: "A".into(), ruby: "a".into() })),
            t(" word")
        ]]
    );
}

#[test]
fn ruby_errors() {
    for src in [
        r"\ruby{親子}{お|や|こ}",
        r"\ruby{親子}{おや|こ/x}",
        r"\ruby{親子}{おや|}",
        r"\ruby{}{a}",
        r"\ruby{親}{}",
        r"\ruby{\ruby{a}{b}}{c}",
        r"\ruby{a{b}}{c}",
        r"\ruby{a}",
    ] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

#[test]
fn other_errors() {
    for src in [
        r"\tatechuyoko{}",
        r"\tatechuyoko{\kern{1pt}}",
        r"\tatechuyoko{a{b}}",
        r"\warichu{}",
        r"\warichu{\ruby{a}{b}}",
        r"\foo{x}",
        r"{",
        r"}",
        r"\#",
        r"\kern{1}",
        r"\kern{1zz}",
    ] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
    // 誤りの後ろも解析を続ける。
    let errs = body_err("\\foo あ \\ruby{a}{b|c} い }");
    assert_eq!(errs.len(), 3, "{errs:#?}");
    // 範囲は原稿のバイト位置。
    let errs =
        parse("---\nchars = 1\nbaselineskip = 1zw\nmode = unpaged\njafont = a\nfont = b\n---\nあ\\foo").unwrap_err();
    let start = errs[0].span.start as usize;
    assert_eq!(
        &"---\nchars = 1\nbaselineskip = 1zw\nmode = unpaged\njafont = a\nfont = b\n---\nあ\\foo"[start..],
        "\\foo"
    );
}

#[test]
fn tatechuyoko() {
    assert_eq!(
        body(r"第\tatechuyoko{12}回"),
        vec![vec![t("第"), InlineKind::TateChuYoko(vec![TcyPart::Text("12".into())]), t("回")]]
    );
    assert_eq!(
        body(r"\tatechuyoko{1\ruby{2}{に}}"),
        vec![vec![InlineKind::TateChuYoko(vec![
            TcyPart::Text("1".into()),
            TcyPart::Ruby(Ruby::new(RubyKind::Group { base: "2".into(), ruby: "に".into() })),
        ])]]
    );
    // 添え字：直前の字か `{…}` が親文字。
    use waritsuke_core::{ScriptColumn, ScriptedBase};
    let s = |base: &str, after| TcyPart::Scripted(ScriptedBase { base: base.into(), after, ..Default::default() });
    assert_eq!(
        body(r"\tatechuyoko{H_2O}"),
        vec![vec![InlineKind::TateChuYoko(vec![s("H", vec![ScriptColumn::sub("2")]), TcyPart::Text("O".into())])]]
    );
    assert_eq!(
        body(r"\tatechuyoko{{cm}^2}"),
        vec![vec![InlineKind::TateChuYoko(vec![s("cm", vec![ScriptColumn::sup("2")])])]]
    );
    assert!(parse(&format!("{FRONT}\\tatechuyoko{{^2}}")).is_err());
    // 縦中横の前後の空白は、中身の最初・最後の字で決める。
    assert_eq!(
        body(r"a \tatechuyoko{b} c"),
        vec![vec![t("a "), InlineKind::TateChuYoko(vec![TcyPart::Text("b".into())]), t(" c")]]
    );
}

#[test]
fn warichu() {
    assert_eq!(
        body(r"本文（\warichu{割注です}）"),
        vec![vec![t("本文（"), InlineKind::Warichu("割注です".into()), t("）")]]
    );
}

#[test]
fn ruby_position_option() {
    let kata = |kind| InlineKind::Ruby(Ruby { kind, position: Some(RubyPosition::Kata) });
    assert_eq!(
        body(r"\ruby[kata]{目}{め}"),
        vec![vec![kata(RubyKind::Group { base: "目".into(), ruby: "め".into() })]]
    );
    assert_eq!(
        body(r"\ruby[naka]{親子}{おや/こ}"),
        vec![vec![InlineKind::Ruby(Ruby {
            kind: RubyKind::Jukugo(pairs(&[("親", "おや"), ("子", "こ")])),
            position: Some(RubyPosition::Naka),
        })]]
    );
    // 二字以上の親文字に区切りのないルビ（グループルビ）には、位置を指定できない。
    for src in [r"\ruby[kata]{山茶花}{さざんか}", r"\ruby[top]{目}{め}", r"\ruby[kata{目}{め}"] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

#[test]
fn ruby_front_matter() {
    let s = doc(&format!("{FRONT}本文")).settings;
    assert_eq!(s.rules.ruby, waritsuke_core::RubyRules::default());
    let src = FRONT.replace(
        "---\nchars",
        "---\nrubyposition = kata\nrubyonkatakana = false\njukugo = jlreq\ntatechuyoko = overflow\nchars",
    );
    let rules = doc(&format!("{src}本文")).settings.rules;
    assert_eq!(rules.tatechuyoko, waritsuke_core::TcyFit::Overflow);
    let r = rules.ruby;
    assert_eq!(r.position, RubyPosition::Kata);
    assert!(!r.overhang_katakana);
    assert_eq!(r.jukugo, waritsuke_core::JukugoMethod::Jlreq);
}

#[test]
fn v040_commands() {
    use waritsuke_core::{Align, ParagraphStyle};
    assert_eq!(
        body(r"\kenten{強調}と\kenten[◦]{点}"),
        vec![vec![
            InlineKind::Emphasis { text: "強調".into(), mark: None },
            t("と"),
            InlineKind::Emphasis { text: "点".into(), mark: Some('◦') },
        ]]
    );
    assert_eq!(
        body(r"\jidori{5zw}{目次}"),
        vec![vec![InlineKind::Jidori { text: "目次".into(), width: Length::Zw(Scaled(5 * 65536)) }]]
    );
    assert_eq!(
        body(r"佐\disc{}{佐}{々}木"),
        vec![vec![
            t("佐"),
            InlineKind::Discretionary {
                pre: vec![],
                post: DiscPart::from_text("佐"),
                nobreak: "々".into(),
                penalty: None
            },
            t("木"),
        ]]
    );
    assert_eq!(
        body(r"a\disc[penalty=200]{k-}{k}{ck}b"),
        vec![vec![
            t("a"),
            InlineKind::Discretionary {
                pre: DiscPart::from_text("k-"),
                post: DiscPart::from_text("k"),
                nobreak: "ck".into(),
                penalty: Some(200)
            },
            t("b"),
        ]]
    );
    let d = doc(&format!("{FRONT}\\para{{align=center, start=2zw, first=-1zw}}見出し\n\n本文"));
    let styles: Vec<ParagraphStyle> = d.blocks.iter().filter_map(paragraph).map(|p| p.style).collect();
    assert_eq!(styles[0].align, Align::Center);
    assert_eq!(styles[0].start_indent, Length::Zw(Scaled(2 * 65536)));
    assert_eq!(styles[0].first_indent, Some(Length::Zw(Scaled(-65536))));
    assert_eq!(styles[1], ParagraphStyle::default());
    for src in [
        r"\kenten{}",
        r"\kenten[ab]{x}",
        r"\jidori{5}{x}",
        r"\jidori{5zw}{}",
        r"\disc{a b}{}{}",
        r"\disc{}{}",
        r"\disc[penalty=-1]{}{}{}",
        r"\disc[foo=1]{}{}{}",
        r"\para{align=left}",
        r"\para{foo=1}",
        r"\para{align}",
        r"\para{start=1zw, start=2zw}",
        r"\para{}\para{}",
    ] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
    let src = FRONT.replace("---\nchars", "---\nwidow = 2\nhyphenate = false\nchars");
    let r = doc(&format!("{src}本文")).settings.rules;
    assert_eq!((r.widow, r.hyphenate), (2, false));
}

#[test]
fn par_newline_noindent() {
    use waritsuke_core::ParagraphStyle;
    // `\par` は空行と同じ。命令の後ろの空白は捨てる。
    assert_eq!(body("一\\par 二"), vec![vec![t("一")], vec![t("二")]]);
    assert_eq!(body("A\\newline B"), vec![vec![t("A"), InlineKind::LineBreak, t("B")]]);
    let d = doc(&format!("{FRONT}\\noindent 字下げなし\n\n次"));
    let styles: Vec<ParagraphStyle> = d.blocks.iter().filter_map(paragraph).map(|p| p.style).collect();
    assert_eq!(styles[0].first_indent, Some(Length::default()));
    assert_eq!(styles[1].first_indent, None);
    // `\para` と一緒に書ける（`first` だけは重ねられない）。
    let d = doc(&format!("{FRONT}\\para{{align=center}}\\noindent 見出し"));
    let p = paragraph(&d.blocks[0]).unwrap();
    assert_eq!((p.style.align, p.style.first_indent), (waritsuke_core::Align::Center, Some(Length::default())));
    for src in [r"\noindent\para{first=1zw}", r"\para{first=1zw}\noindent"] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

#[test]
fn v04x_options() {
    use waritsuke_core::{BracketOverhang, GroupRubySpacing, RubyLineEdge, RubyOverhang, RubyReach};
    let keys = "rubyoverhang = half\nrubyopeningbracket = none\njukugoreach = 1.5\ngroupruby = justify\n\
                grouprubyends = 1.5\nrubylineedge = base\nwarichugap = 0.5zw\n";
    let src = FRONT.replace("---\nchars", &format!("---\n{keys}chars"));
    let r = doc(&format!("{src}本文")).settings.rules;
    let ruby = r.ruby;
    assert_eq!(
        (ruby.overhang, ruby.opening_bracket, ruby.jukugo_reach, ruby.group, ruby.group_end_limit, ruby.line_edge),
        (
            RubyOverhang::Half,
            BracketOverhang::None,
            RubyReach::OneAndHalf,
            GroupRubySpacing::Justify,
            RubyReach::OneAndHalf,
            RubyLineEdge::Base
        )
    );
    assert_eq!(r.warichu_gap, Some(Length::Zw(Scaled(32768))));
    let src = FRONT.replace("---\nchars", "---\nwarichugap = none\nchars");
    assert_eq!(doc(&format!("{src}本文")).settings.rules.warichu_gap, None);
    let src = FRONT.replace("---\nchars", "---\nrestoreiteration = true\nchars");
    assert!(doc(&format!("{src}本文")).settings.rules.restore_iteration_mark);
    // 既定は JLReq の原則。
    let r = doc(&format!("{FRONT}本文")).settings.rules;
    assert_eq!(r.ruby, waritsuke_core::RubyRules::default());
    assert!(!r.restore_iteration_mark);
}

/// 空き行：`\blankline`・`\blankline[n]`、段落のないところの `\par`（`\par\par` の二つ目）。続く空き行は一つにまとめる。
#[test]
fn blank_lines() {
    let blocks = |text: &str| -> Vec<String> {
        doc(&format!("{FRONT}{text}"))
            .blocks
            .iter()
            .map(|b| match b {
                Block::Paragraph(p) => format!("P{}", p.inlines.len()),
                Block::BlankLines(n) => format!("B{n}"),
                _ => unreachable!(),
            })
            .collect()
    };
    assert_eq!(blocks("一\\par\\par 二"), ["P1", "B1", "P1"]);
    assert_eq!(blocks("一\n\n\\par\n\n二"), ["P1", "B1", "P1"]);
    assert_eq!(blocks("一\n\\blankline\n二"), ["P1", "B1", "P1"]);
    assert_eq!(blocks("一\\blankline[3]\\par\\blankline 二"), ["P1", "B5", "P1"]);
    // 一つの `\par`・空行は段落を終えるだけ。
    assert_eq!(blocks("一\\par\n\n二"), ["P1", "P1"]);
    for src in [r"\blankline[0]", r"\blankline[x]", r"\blankline[-1]"] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

/// 見出し：`\heading{…}` のある段落は別行見出し。階層ごとの既定（字の大きさ、行取り、縦組の字下げ・横組の
/// 中央そろえ）と、`\para` での上書き。
#[test]
fn headings() {
    use waritsuke_core::{Align, Heading};
    let heading = |front: &str, text: &str| -> Heading {
        let d = doc(&format!("{front}{text}"));
        match d.blocks.into_iter().next() {
            Some(Block::Heading(h)) => h,
            other => panic!("見出しでない：{other:?}"),
        }
    };
    let h = heading(FRONT, "\\heading{}第一章");
    assert_eq!((h.level, h.size, h.lines), (1, Scaled(65536 * 14 / 9), 5));
    assert_eq!(h.paragraph.style.start_indent, Length::Zw(Scaled(4 * 65536)));
    assert_eq!(h.paragraph.style.align, Align::Start);
    let h = heading(FRONT, "\\heading{level=3, lines=1, size=1.2}小見出し");
    assert_eq!((h.level, h.size.0, h.lines), (3, (1.2f64 * 65536.0).round() as i32, 1));
    assert_eq!(h.paragraph.style.start_indent, Length::Zw(Scaled(8 * 65536)));
    assert_eq!(h.span, waritsuke_core::HeadingSpan::Column);
    assert_eq!(heading(FRONT, "\\heading{span=all}章").span, waritsuke_core::HeadingSpan::All);
    // 横組の大・中見出しは中央そろえ、字下げなし。`\para` は既定に重ねる（前に書いても後ろに書いても）。
    let yoko = FRONT.replace("---\nchars", "---\ndirection = yoko\nchars");
    let h = heading(&yoko, "\\heading{level=2}節");
    assert_eq!((h.paragraph.style.align, h.paragraph.style.start_indent), (Align::Center, Length::default()));
    let h = heading(&yoko, "\\para{start=2zw}\\heading{level=2}節");
    assert_eq!(
        (h.paragraph.style.align, h.paragraph.style.start_indent),
        (Align::Center, Length::Zw(Scaled(2 * 65536)))
    );
    // 本文の段落は見出しにならない。
    assert_eq!(body("\\heading{}見出し\n\n本文").len(), 1);
    for src in [
        r"\heading{level=0}a",
        r"\heading{lines=x}a",
        r"\heading{size=0}a",
        r"\heading{color=red}a",
        r"\heading{}\heading{}a",
    ] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

/// 添え字：`\sup`・`\sub`・`\subsup`。
#[test]
fn scripts() {
    use waritsuke_core::{ScriptColumn as C, ScriptedBase};
    let sc =
        |b: &str, before: Vec<C>, after: Vec<C>| InlineKind::Scripted(ScriptedBase { base: b.into(), before, after });
    let both = |sup: &str, sub: &str| C { sup: Some(sup.into()), sub: Some(sub.into()) };
    assert_eq!(
        body("25 \\sup{m}{2}、\\sub{H}{2}O、\\subsup{x}{i}{2}"),
        vec![vec![
            t("25 "),
            sc("m", vec![], vec![C::sup("2")]),
            t("、"),
            sc("H", vec![], vec![C::sub("2")]),
            t("O、"),
            sc("x", vec![], vec![C::sub("i"), C::sup("2")]),
        ]]
    );
    for src in [r"\sup{m}{}", r"\subsup{x}{i}"] {
        assert!(!body_err(src).is_empty(), "{src}");
    }
    // TeX 風の記法。
    assert_eq!(body("m^2"), vec![vec![sc("m", vec![], vec![C::sup("2")])]]);
    assert_eq!(body("H_2O"), vec![vec![sc("H", vec![], vec![C::sub("2")]), t("O")]]);
    assert_eq!(body("面積a^{12}"), vec![vec![t("面積"), sc("a", vec![], vec![C::sup("12")])]]);
    for src in ["x^1_2", "x_2^1"] {
        assert_eq!(body(src), vec![vec![sc("x", vec![], vec![both("1", "2")])]], "{src}");
    }
    assert_eq!(body("x^1{}_2"), vec![vec![sc("x", vec![], vec![C::sup("1"), C::sub("2")])]]);
    assert_eq!(body("x_2{}^1"), vec![vec![sc("x", vec![], vec![C::sub("2"), C::sup("1")])]]);
    assert_eq!(body("x^1{}y"), vec![vec![sc("x", vec![], vec![C::sup("1")]), t("y")]]);
    assert_eq!(body("{xy}^2"), vec![vec![sc("xy", vec![], vec![C::sup("2")])]]);
    // 前に付く添え字：列は親文字に近い方から持つ。
    assert_eq!(body("^^ax"), vec![vec![sc("x", vec![C::sup("a")], vec![])]]);
    assert_eq!(body("__ax"), vec![vec![sc("x", vec![C::sub("a")], vec![])]]);
    assert_eq!(body("^^a__bx"), vec![vec![sc("x", vec![both("a", "b")], vec![])]]);
    assert_eq!(body("^^a{}__bx"), vec![vec![sc("x", vec![C::sub("b"), C::sup("a")], vec![])]]);
    assert_eq!(body("^^{14}__6C^+"), vec![vec![sc("C", vec![both("14", "6")], vec![C::sup("+")])]]);
    assert_eq!(body("a\\^b\\_c"), vec![vec![t("a^b_c")]]);
    for src in ["^2", "a ^2", "x^1^2", "x^", "x^{}", "^^a", "^^a{} x"] {
        assert!(!body_err(src).is_empty(), "{src}");
    }
}

#[test]
fn heading_front_matter() {
    use waritsuke_core::HeadingLineGap;
    let src = FRONT.replace("---\nchars", "---\nheadinggap = third\nheadingevenpageend = next\nchars");
    let r = doc(&format!("{src}本文")).settings.rules;
    assert_eq!((r.heading.line_gap, r.heading.keep_at_even_page_end), (HeadingLineGap::Third, false));
    let r = doc(&format!("{FRONT}本文")).settings.rules;
    assert_eq!(
        (r.heading.line_gap, r.heading.keep_at_even_page_end, r.connect_dashes),
        (HeadingLineGap::Half, true, false)
    );
}

/// 別行の引用：`\begin{quote}[…]` から `\end{quote}` までの段落を一つの引用にする。
#[test]
fn quotes() {
    use waritsuke_core::Quote;
    let blocks = |text: &str| doc(&format!("{FRONT}{text}")).blocks;
    let b = blocks("前\n\n\\begin{quote}\n引\n\n用\n\\end{quote}\n後");
    assert_eq!(b.len(), 3);
    let Block::Quote(q) = &b[1] else { panic!("{:?}", b[1]) };
    assert_eq!(q.paragraphs().count(), 2);
    assert_eq!(
        Quote { blocks: vec![], ..q.clone() },
        Quote {
            blocks: vec![],
            size: Scaled(65536 * 8 / 9),
            leading: None,
            start_indent: Length::Zw(Scaled(2 * 65536)),
            end_indent: Length::Abs(Sp::ZERO),
            span: false,
            frame: None,
        }
    );
    let b = blocks("\\begin{quote}[size=0.75, leading=0.5zw, start=3zw, end=1zw]引\\end{quote}");
    let Block::Quote(q) = &b[0] else { panic!() };
    assert_eq!(
        (q.size, q.leading, q.start_indent, q.end_indent),
        (Scaled(49152), Some(Length::Zw(Scaled(32768))), Length::Zw(Scaled(3 * 65536)), Length::Zw(Scaled(65536)))
    );
    for src in [
        r"\begin{quote}引",
        r"引\end{quote}",
        r"\begin{quote}\begin{quote}引\end{quote}",
        r"\begin{quote}\heading{}引\end{quote}",
        r"\begin{quote}[size=0]引\end{quote}",
        r"\begin{quote}[width=1zw]引\end{quote}",
        r"\begin{figure}引\end{quote}",
    ] {
        assert!(!body_err(src).is_empty(), "{src}");
    }
}

/// 改ページ：`\newpage`（改ページ）・`\newpage[recto]`（改丁）・`\newpage[verso]`・`\newpage[column]`（改段）。
/// 段落を終える。
#[test]
fn page_breaks() {
    use waritsuke_core::PageBreak;
    let blocks = doc(&format!("{FRONT}一\\newpage 二\\newpage[recto]\n\\newpage[verso]三\\newpage[column]")).blocks;
    let kinds: Vec<_> = blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph(_) => None,
            Block::PageBreak(k) => Some(*k),
            _ => unreachable!(),
        })
        .collect();
    use PageBreak::{Column, Page, Recto, Verso};
    assert_eq!(kinds, [None, Some(Page), None, Some(Recto), Some(Verso), None, Some(Column)]);
    for src in [r"\newpage[odd]", r"\begin{quote}一\newpage 二\end{quote}"] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }
}

/// 逆ノンブルを通しノンブルと別の位置に置く：書き方は同じで、増え方が逆。
#[test]
fn reverse_folio() {
    let front = "---\nchars = 40\nbaselineskip = 1.75zw\npaper = 100mm x 100mm\nlines = 10\nhead = 10mm\n\
                 gutter = 10mm\njafont = ja.otf\nfont = latin.otf\nfoliopos = foreedge-bottom\n\
                 revfoliopos = foreedge-top\nrevfoliostart = 320\n---\n本文";
    let PageMode::Paged { pagination, .. } = doc(front).settings.page.mode else { panic!() };
    assert_eq!(pagination.folio_marks.len(), 2);
    assert_eq!(pagination.folio_marks[0].numbering, None);
    assert_eq!(pagination.folio_marks[1].numbering, Some(numbering(320, FolioStyle::Arabic, FolioOrder::Descending)));
    let only_pos = front.replace("revfoliostart = 320\n", "");
    assert!(parse(&only_pos).is_err());
}

/// フォントは名前でも書ける。上書きは繰り返して書いた順、代替はカンマで区切った順。
#[test]
#[allow(clippy::single_range_in_vec_init)]
fn fonts_by_name_with_overrides_and_fallback() {
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\n\
               jafont = \"Noto Serif CJK JP\" bold\nfont = TeX Gyre Termes\n\
               override = \"Kana\" U+3041-309F\noverride = digits.otf U+30-39\n\
               fallback = \"Sym\" italic, \"Emoji\" U+1F300-1FAFF\n---\n本文";
    let f = doc(src).settings.fonts;
    assert_eq!(f.ja.bytes(), b"Noto Serif CJK JP:700:false");
    assert_eq!(f.latin.bytes(), b"TeX Gyre Termes:400:false");
    let o: Vec<_> = f.overrides.iter().map(|r| (r.font.bytes().to_vec(), r.chars.clone())).collect();
    assert_eq!(
        o,
        vec![
            (b"Kana:400:false".to_vec(), Some(vec!['\u{3041}'..='\u{309F}'])),
            (b"digits.otf".to_vec(), Some(vec!['0'..='9'])),
        ]
    );
    let fb: Vec<_> = f.fallback.iter().map(|r| (r.font.bytes().to_vec(), r.chars.clone())).collect();
    assert_eq!(
        fb,
        vec![(b"Sym:400:true".to_vec(), None), (b"Emoji:400:false".to_vec(), Some(vec!['\u{1F300}'..='\u{1FAFF}']))]
    );
    let errs = parse(&src.replace("\" bold", "\" heavy")).unwrap_err();
    assert!(errs[0].message.contains("heavy"), "{errs:?}");
}

/// 注：中身は本文と同じに読み（命令・空行の段落）、`\endnotes` は後注を置くブロック。注の中の注は誤り。
#[test]
fn notes() {
    use waritsuke_core::{MarkPlacement, NoteKind, NoteNumberStyle, NoteReset};
    let blocks =
        doc(&format!("{FRONT}猫\\footnote{{\\ruby{{吾輩}}{{わがはい}}\n\n二段落目}}だ\\endnote{{後}}\n\\endnotes"))
            .blocks;
    let Block::Paragraph(p) = &blocks[0] else { panic!("{blocks:?}") };
    let notes: Vec<_> = p
        .inlines
        .iter()
        .filter_map(|i| match &i.kind {
            InlineKind::Note(n) => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(notes.iter().map(|n| n.kind).collect::<Vec<_>>(), [NoteKind::Footnote, NoteKind::Endnote]);
    assert_eq!(notes[0].body.len(), 2);
    assert!(matches!(notes[0].body[0].inlines[0].kind, InlineKind::Ruby(_)));
    assert!(matches!(blocks[1], Block::Endnotes));
    for src in [
        r"\footnote{一\endnote{二}}",
        r"\footnote{}",
        r"\footnote{\heading{level=1}見出}",
        r"\begin{quote}一\endnotes\end{quote}",
    ] {
        assert_eq!(body_err(src).len(), 1, "{src}");
    }

    // 設定。
    let front = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\n\
                 endnotemark = interlinear\nendnotenumber = kanji\nendnoteprefix = \"［\"\nendnotesuffix = \"］\"\n\
                 endnotereset = 2\nendnotesize = 0.7\nendnoteindent = 3zw\nfootnotenumber = symbols\n---\n本文";
    let s = doc(front).settings;
    let e = &s.notes.endnote;
    assert_eq!(
        (e.mark, e.numbering.style, e.numbering.reset),
        (MarkPlacement::Interlinear, NoteNumberStyle::Kanji, NoteReset::Heading(2))
    );
    assert_eq!(e.numbering.label(2), "［二］");
    assert_eq!((e.size, e.indent), (Scaled(45875), Length::Zw(Scaled(3 * 65536))));
    assert_eq!(s.notes.footnote.numbering.style, NoteNumberStyle::Symbols);
    // 縦組の既定の括弧。
    assert_eq!(s.notes.sidenote.numbering.label(1), "（1）");

    // 頭注と並列注の領域。
    let blocks = doc(&format!("{FRONT}猫\\headnote{{頭}}")).blocks;
    let Block::Paragraph(p) = &blocks[0] else { panic!("{blocks:?}") };
    assert!(p.inlines.iter().any(|i| matches!(&i.kind, InlineKind::Note(n) if n.kind == NoteKind::Headnote)));
    let front = "---\nchars = 40\nbaselineskip = 1.75zw\njafont = ja.otf\nfont = latin.otf\n\
                 mode = unpaged\nparallelarea = margin\nsidenoteside = right\nparallelchars = 18\nparallelgap = 3zw\n\
                 headnotesize = 0.7\n---\n本文";
    let s = doc(front).settings;
    let p = &s.notes.parallel;
    assert_eq!(
        (p.area, p.side, p.chars, p.gap),
        (waritsuke_core::ParallelArea::Margin, waritsuke_core::SidenoteSide::Right, 18, Length::Zw(Scaled(3 * 65536)))
    );
    assert_eq!(s.notes.headnote.size, Scaled(45875));
}

#[test]
fn inline_styles() {
    use waritsuke_core::{FontShape, FontWeight, InlineStyle};
    let d = doc(&format!(
        "{FRONT}あ\\textbf{{い\\textit{{Ab}}}}う\\textstyle{{family=sans, size=1.5, raise=1pt}}{{\\ruby{{漢}}{{かん}}}}"
    ));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let styles: Vec<(&InlineKind, &InlineStyle)> = p.inlines.iter().map(|i| (&i.kind, &i.style)).collect();
    assert_eq!(styles.len(), 5, "{styles:?}");
    assert_eq!(styles[0].1, &InlineStyle::default());
    let style = |f: &dyn Fn(&mut InlineStyle)| {
        let mut s = InlineStyle::default();
        f(&mut s);
        s
    };
    assert_eq!(styles[1], (&t("い"), &style(&|s| s.weight = FontWeight::BOLD)));
    assert_eq!(styles[2].1, &style(&|s| (s.weight, s.shape) = (FontWeight::BOLD, FontShape::Italic)));
    assert_eq!(styles[3], (&t("う"), &InlineStyle::default()));
    assert!(matches!(styles[4].0, InlineKind::Ruby(_)));
    assert_eq!(
        styles[4].1,
        &style(&|s| {
            s.family = "sans".into();
            s.size = Scaled(65536 * 3 / 2);
            s.raise = Length::Abs(Sp(65536));
        })
    );
    let d = doc(&format!("{FRONT}\\textgt{{あ\\textmc{{い}}}}\\raise{{1pt}}{{\\raise{{1pt}}{{E}}}}"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let s: Vec<&InlineStyle> = p.inlines.iter().map(|i| &i.style).collect();
    assert_eq!(s[0].family, "gothic");
    assert_eq!(s[1], &InlineStyle::default());
    assert_eq!(s[2].raise, Length::Abs(Sp(2 * 65536)));
    assert!(!body_err("\\textstyle{shape=bold}{a}").is_empty());
    assert!(!body_err("\\textstyle{color=nosuchcolor}{a}").is_empty());
}

#[test]
fn front_matter_faces() {
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\nface = sans latin bold \"S\"\nface = sans ja s.otf\nface = rm ja bold b.otf\n---\n本文";
    let f = doc(src).settings.fonts;
    assert_eq!(f.faces.len(), 3);
    assert_eq!(f.faces[0].font.bytes(), b"S:700:false");
    assert_eq!(f.faces[1].family, "sans");
    // `rm` は主のファミリー（名前が空）。
    assert_eq!(f.faces[2].family, "");
    // 従属フォント：既定は `sans` の和文が `gothic`、`gothic` の欧文が `sans`。書いた組は書いたとおり。
    use waritsuke_core::{FamilyLink, Script};
    let link = |family: &str, script, to: &str| FamilyLink { family: family.into(), script, to: to.into() };
    assert_eq!(f.links, [link("sans", Script::Ja, "gothic"), link("gothic", Script::Latin, "sans")]);
    let f =
        doc(&src.replace("---\n本文", "facelink = sans ja rm\nfacelink = mono ja gothic\n---\n本文")).settings.fonts;
    assert_eq!(
        f.links,
        [link("sans", Script::Ja, ""), link("mono", Script::Ja, "gothic"), link("gothic", Script::Latin, "sans")]
    );
    assert!(parse(&src.replace("---\n本文", "facelink = sans ja\n---\n本文")).is_err());
    assert!(parse(&src.replace("---\n本文", "facelink = sans ja a\nfacelink = sans ja b\n---\n本文")).is_err());
}

#[test]
fn heading_levels_and_faces() {
    use waritsuke_core::{FontWeight, Heading, InlineStyle};
    let front = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\n\
                 heading1 = family=gothic, weight=bold, lines=4\nheading3 = size=1\n---\n";
    let heading = |body: &str| -> Heading {
        match doc(&format!("{front}{body}")).blocks.into_iter().next() {
            Some(Block::Heading(h)) => h,
            other => panic!("{other:?}"),
        }
    };
    // 階層の既定の書体が、見出しの文字列の書体になる。中の命令はその上に重ねる。
    let h = heading("\\heading{}見出し\\textmc{本文体}");
    assert_eq!(h.lines, 4);
    let mut gothic = InlineStyle::default();
    (gothic.family, gothic.weight) = ("gothic".into(), FontWeight::BOLD);
    assert_eq!(h.paragraph.inlines[0].style, gothic);
    let mut plain = gothic.clone();
    plain.family = String::new();
    assert_eq!(h.paragraph.inlines[1].style, plain);
    // `\heading` の引数で上書きする。
    let h = heading("\\heading{level=1, family=rm, lines=2}見出し");
    assert_eq!((h.lines, h.paragraph.inlines[0].style.family.as_str()), (2, ""));
    assert_eq!(h.paragraph.inlines[0].style.weight, FontWeight::BOLD);
    // 階層 4 以上は、指定がなければ階層 3（フロントマターの指定を含む）と同じ。
    let h = heading("\\heading{level=5}見出し");
    assert_eq!(h.size, Scaled::ONE);
    assert_eq!(h.paragraph.inlines[0].style, InlineStyle::default());
    // 誤り。
    assert!(parse(&front.replace("heading3 = size=1", "heading3 = level=2")).is_err());
    assert!(parse(&front.replace("heading3 = size=1", "heading3 = raise=1pt")).is_err());
    assert!(!body_err("\\heading{shape=round}見出し").is_empty());
}

#[test]
fn heading_subtitles() {
    use waritsuke_core::{Align, Heading};
    let heading = |front_extra: &str, body: &str| -> Heading {
        let src = format!(
            "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\n{front_extra}---\n{body}"
        );
        match doc(&src).blocks.into_iter().next() {
            Some(Block::Heading(h)) => h,
            other => panic!("{other:?}"),
        }
    };
    // 副題の書体（見出しの書体に重ねる）、副題との間、行取りの中の位置。
    let h = heading(
        "heading1 = family=gothic, weight=bold, subfamily=rm, subgap=3pt, offset=1zw\n",
        "\\heading{}見出し\\subtitle{副題}",
    );
    let sub = h.subtitle.as_ref().unwrap();
    assert_eq!(sub.paragraph.inlines[0].style.family, "");
    assert_eq!(sub.paragraph.inlines[0].style.weight, waritsuke_core::FontWeight::BOLD);
    assert_eq!(h.paragraph.inlines[0].style.family, "gothic");
    assert_eq!(sub.gap, Some(waritsuke_core::Length::Abs(waritsuke_core::Sp(3 * 65536))));
    assert_eq!(h.offset, Some(waritsuke_core::Length::Zw(Scaled::ONE)));
    // 縦組の大見出し（4 字下げ、行頭そろえ）：副題は 2/3 の大きさで、さらに 2 字下げる。
    let h = heading("", "\\heading{level=1}第一章\\subtitle{\\textbf{序}論}");
    let sub = h.subtitle.expect("副題");
    assert_eq!(sub.size, Scaled(h.size.0 * 2 / 3));
    assert_eq!(sub.paragraph.style.start_indent, Length::Zw(Scaled(65536 * 6)));
    assert_eq!(sub.paragraph.inlines.len(), 2);
    // 横組の大見出し（中央そろえ）：副題も中央そろえ。大きさと下げは指定できる。
    let h = heading("direction = yoko\n", "\\heading{subsize=1.1}題\\subtitle{副}");
    let sub = h.subtitle.expect("副題");
    assert_eq!((sub.size, sub.paragraph.style.align), (Scaled(72090), Align::Center));
    // 見出しの書体を受け継ぐ。
    let h = heading("heading1 = family=gothic\n", "\\heading{}題\\subtitle{副}");
    assert_eq!(h.subtitle.unwrap().paragraph.inlines[0].style.family, "gothic");
    for src in [
        "題\\subtitle{副}",
        "\\heading{}題\\subtitle{a}\\subtitle{b}",
        "\\heading{}題\\subtitle{}",
        "\\heading{start=1mm}題",
    ] {
        assert!(!body_err(src).is_empty(), "{src}");
    }
}

#[test]
fn run_in_headings() {
    use waritsuke_core::HeadingForm;
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\n\
               heading4 = form=runin, size=1, family=gothic\n---\n\\heading{level=4}見出し\n\n本文";
    let d = doc(src);
    let Some(Block::Heading(h)) = d.blocks.first() else { panic!("{:?}", d.blocks) };
    assert_eq!((h.form, h.size), (HeadingForm::RunIn, Scaled::ONE));
    assert!(matches!(d.blocks[1], Block::Paragraph(_)));
    assert!(!body_err("\\heading{form=runin}見\\subtitle{副}").is_empty());
    assert!(!body_err("\\heading{form=inline}見").is_empty());
}

#[test]
fn heading_punct_and_afterlines() {
    use waritsuke_core::HeadingPunctuation;
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\n\
               heading2 = punct=quarter, afterlines=2\n---\n\\heading{level=2}「見」\n\n\\heading{level=2, punct=solid}見";
    let hs: Vec<_> = doc(src)
        .blocks
        .into_iter()
        .filter_map(|b| match b {
            Block::Heading(h) => Some(h),
            _ => None,
        })
        .collect();
    assert_eq!((hs[0].punctuation, hs[0].lines_after_heading), (HeadingPunctuation::Quarter, Some(2)));
    assert_eq!(hs[1].punctuation, HeadingPunctuation::Solid);
    assert!(!body_err("\\heading{punct=eighth}見").is_empty());
}

#[test]
fn default_align() {
    use waritsuke_core::Align;
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = latin.otf\nalign = center\n---\n\
               一\n\n\\para{align=end}二\n\n\\heading{}見\n\n\\begin{quote}引\\end{quote}";
    let aligns: Vec<Align> = doc(src)
        .blocks
        .iter()
        .flat_map(|b| match b {
            Block::Paragraph(p) => vec![p.style.align],
            Block::Heading(h) => vec![h.paragraph.style.align],
            Block::Quote(q) => q.paragraphs().map(|p| p.style.align).collect(),
            _ => vec![],
        })
        .collect();
    // 段落は既定、`\para` で上書き、見出しは見出しの既定（縦組の大見出しは行頭そろえ）、引用も既定。
    assert_eq!(aligns, vec![Align::Center, Align::End, Align::Start, Align::Center]);
    assert!(parse(&src.replace("align = center", "align = left")).is_err());
}

#[test]
fn title_page_and_nofolio() {
    use waritsuke_core::TitlePageKind;
    let src =
        format!("{FRONT}前\n\n\\begin{{titlepage}}[kind=half]\\heading{{}}扉\n\n著\\end{{titlepage}}\\nofolio 後");
    let d = doc(&src);
    let [Block::Paragraph(_), Block::TitlePage(t), Block::NoFolio, Block::Paragraph(_)] = d.blocks.as_slice() else {
        panic!("{:?}", d.blocks);
    };
    assert_eq!((t.kind, t.folio, t.content.len(), t.paragraphs().count()), (TitlePageKind::Half, false, 2, 2));
    let t = |body: &str| parse(&format!("{FRONT}{body}"));
    assert!(t("\\begin{titlepage}[folio=true]\\heading{}扉\\end{titlepage}").is_ok());
    // 見出しはなくてもよい。中身は見出し・段落・空き行だけ。閉じる。知らない指定。
    assert!(t("\\begin{titlepage}扉\\blankline 著\\end{titlepage}").is_ok());
    assert!(t("\\begin{titlepage}\\heading{}扉\n\n\\newpage 著\\end{titlepage}").is_err());
    assert!(t("\\begin{titlepage}\\heading{}扉").is_err());
    assert!(t("\\begin{titlepage}[kind=quarter]\\heading{}扉\\end{titlepage}").is_err());
    assert!(t("\\begin{quote}\\nofolio\\end{quote}").is_err());
}

#[test]
fn folio_switch() {
    let d = doc(&format!("{FRONT}前\\folio[style=roman, start=3, order=descending]後\\folio 終"));
    let [_, Block::Folio(a), _, Block::Folio(b), _] = d.blocks.as_slice() else { panic!("{:?}", d.blocks) };
    assert_eq!(*a, numbering(3, FolioStyle::RomanLower, FolioOrder::Descending));
    assert_eq!(*b, numbering(1, FolioStyle::Arabic, FolioOrder::Ascending));
    for src in ["\\folio[style=x]", "\\folio[start=-1]", "\\folio[a=1]", "\\begin{quote}\\folio\\end{quote}"] {
        assert!(parse(&format!("{FRONT}前{src}後")).is_err(), "{src}");
    }
}

#[test]
fn objects() {
    use waritsuke_core::{Align, Anchor, Edge, ObjectWrap, Placement, Plane, Region, Side, TitleItem};
    let src = format!(
        "{FRONT}\\object[lines=3, length=2zw, wrap=around, alt=\"図1, 地図\", name=map]{{fig/map.png}}本文\n\n\
         \\blockobject[lines=4, align=start, alt=表]{{t.svg}}\
         \\overlay[anchor=textblock, plane=under, level=-1, above=a b, repeat=true, name=hashira]{{h.png}}\
         \\overlay[anchor=map]{{mark.png}}後\\endoverlay{{hashira}}\
         \\begin{{titlepage}}\\overlay[anchor=column1]{{cover.png}}\\blockobject{{logo.png}}\\end{{titlepage}}"
    );
    let d = doc(&src);
    let [
        Block::Paragraph(p),
        Block::Object(b),
        Block::Overlay(h),
        Block::Overlay(m),
        Block::Paragraph(_),
        Block::OverlayEnd(end),
        Block::TitlePage(t),
    ] = d.blocks.as_slice()
    else {
        panic!("{:?}", d.blocks);
    };
    let InlineKind::Object(o) = &p.inlines[0].kind else { panic!("{:?}", p.inlines) };
    assert_eq!(
        (o.object.key.as_str(), o.object.alt.as_str(), o.object.name.as_deref(), o.lines, o.length, o.wrap),
        ("fig/map.png", "図1, 地図", Some("map"), 3, Length::Zw(Scaled(2 * 65536)), ObjectWrap::RunAround)
    );
    let d2 = doc(&format!("{FRONT}\\blockobject[height=40mm]{{x.png}}"));
    assert!(matches!(&d2.blocks[0], Block::Object(o) if matches!(o.lines, waritsuke_core::BlockLines::Length(_))));
    assert!(parse(&format!("{FRONT}\\blockobject[height=40mm, lines=2]{{x.png}}")).is_err());
    assert_eq!(
        (b.object.key.as_str(), b.object.alt.as_str(), b.lines, b.align),
        ("t.svg", "表", waritsuke_core::BlockLines::Lines(4), Align::Start)
    );
    assert_eq!(
        (h.anchor.clone(), h.layer.plane, h.layer.level, h.repeat),
        (Anchor::Region(Region::TextBlock), Plane::Under, -1, true)
    );
    assert_eq!(h.layer.above, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(m.anchor, Anchor::Object("map".into()));
    assert_eq!(end, "hashira");
    assert!(matches!(
        t.content.as_slice(),
        [TitleItem::Overlay(c), TitleItem::Object(_)] if c.anchor == Anchor::Region(Region::Column(0))
    ));
    // 既定：1 行、1 字、行送りを広げる。
    let InlineKind::Object(o) = &body("\\object{a.png}")[0][0] else { panic!() };
    assert_eq!((o.lines, o.length, o.wrap), (1, Length::Zw(Scaled::ONE), ObjectWrap::Expand));
    let t = |body: &str| parse(&format!("{FRONT}{body}"));
    // 命令に合わないキー、値の誤り、空のパス、引用の中のブロック。
    assert!(t("\\object[align=start]{a.png}").is_err());
    assert!(t("\\blockobject[wrap=around]{a.png}").is_err());
    assert!(t("\\overlay[anchor=column0]{a.png}").is_err());
    assert!(t("\\object[lines=0]{a.png}").is_err());
    assert!(t("\\object{}").is_err());
    assert!(t("\\begin{quote}\\blockobject{a.png}\\end{quote}").is_ok(), "引用の中の図版");
    // 位置：領域の辺から。
    let d = doc(&format!("{FRONT}\\overlay[left=textblock.right+3mm, width=2zw, bottom=folio1.top-1zw]{{h.png}}本文"));
    let Block::Overlay(h) = &d.blocks[0] else { panic!("{:?}", d.blocks) };
    let e = |region, side, offset| Some(Edge { region, side, offset });
    assert_eq!(
        h.place,
        Placement {
            left: e(Region::TextBlock, Side::Right, Length::Abs(Sp(3 * 7227 * 65536 / 2540))),
            width: Some(Length::Zw(Scaled(2 * 65536))),
            bottom: e(Region::Folio(0), Side::Top, Length::Zw(Scaled(-65536))),
            ..Placement::default()
        }
    );
    assert!(t("\\overlay[left=paper.left, right=paper.right, width=3mm]{a.png}").is_err());
    // 領域の名前でなければ、飾りが公開した領域。注の領域。
    let d = doc(&format!(
        "{FRONT}\\overlay[left=map.left, width=1zw, anchor=notes1]{{a.png}}\\overlay[anchor=sidenotes]{{b.png}}本文"
    ));
    let [Block::Overlay(a), Block::Overlay(b), ..] = &d.blocks[..] else { panic!("{:?}", d.blocks) };
    assert_eq!(a.place.left.as_ref().map(|e| &e.region), Some(&Region::Named("map".into())));
    assert_eq!(a.anchor, Anchor::Region(Region::Notes(0)));
    assert_eq!(b.anchor, Anchor::Region(Region::Parallel(waritsuke_core::NoteKind::Sidenote)));
    assert!(t("\\overlay[left=paper.middle]{a.png}").is_err());
}

/// 振分け：`|` で項目、`/` で項目の中の行。括弧は `open`・`close`・画像のどれかで両側に付く。
#[test]
fn furiwake() {
    use waritsuke_core::{Bracket, BracketKind, Furiwake, Object};
    use waritsuke_core::{Ruby, RubyKind, TcyPart};
    let k = body(
        r"\furiwake[lines=2, fontsize=0.6zw, open=〔, closeimage=b.png, bracketwidth=0.5]{上手|下手/\ruby{奥}{おく}}",
    );
    let t = |s: &str| vec![TcyPart::Text(s.into())];
    let oku = Ruby::new(RubyKind::Group { base: "奥".into(), ruby: "おく".into() });
    let half = Scaled(65536 / 2);
    assert_eq!(
        k,
        vec![vec![InlineKind::Furiwake(Furiwake {
            items: vec![vec![t("上手")], vec![t("下手"), vec![TcyPart::Ruby(oku)]]],
            lines: Some(2),
            size: Length::Zw(Scaled((0.6f64 * 65536.0).round() as i32)),
            brackets: [
                Some(Bracket { kind: BracketKind::Char('〔'), width: half }),
                Some(Bracket {
                    kind: BracketKind::Object(Object { key: "b.png".into(), ..Object::default() }),
                    width: half
                }),
            ],
            ..Furiwake::default()
        })]]
    );
    // 括弧を書かなければ括弧なし。
    let k = body(r"\furiwake{甲|乙}");
    assert!(matches!(&k[0][0], InlineKind::Furiwake(f) if f.brackets == [None, None] && f.items.len() == 2));
    // 値を空にした側には付けない。`"…"` の中には `]` を書ける。
    let k = body(r#"\furiwake[open="]", close=]{甲|乙}"#);
    let InlineKind::Furiwake(f) = &k[0][0] else { panic!() };
    assert_eq!(f.brackets[0].as_ref().map(|b| &b.kind), Some(&BracketKind::Char(']')));
    assert!(f.brackets[1].is_none());
    assert!(!body_err(r"\furiwake{甲||乙}").is_empty());
    assert!(!body_err(r"\furiwake{甲|\kenten{乙}}").is_empty());
    assert!(!body_err(r"\furiwake[open=ab]{甲|乙}").is_empty());
}

/// `\mbox`：中身は本文と同じに読み、改行しない指定を付ける（書体の命令と重ねられる）。
#[test]
fn mbox() {
    let d = doc(&format!("{FRONT}前\\mbox{{い\\textbf{{う}}}}後"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let flags: Vec<bool> = p.inlines.iter().map(|i| i.style.no_break).collect();
    assert_eq!(flags, vec![false, true, true, false]);
    assert_eq!(p.inlines[2].style.weight.0, 700);
}

/// 物理量：`\qty{数}{単位}`・`\unit{単位}`・`\quantity{量記号}` と、フロントマターの `unitbreak`。
#[test]
fn quantities() {
    use waritsuke_core::{InlineKind, TextRole};
    let d = doc(&format!("{FRONT}重さ\\qty{{2}}{{kg}}、速さ\\quantity{{v}}は3\\unit{{m/s}}"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let parts: Vec<(String, TextRole)> = p
        .inlines
        .iter()
        .map(|i| match &i.kind {
            InlineKind::Text(t) => (t.clone(), i.style.role),
            k => panic!("{k:?}"),
        })
        .collect();
    let (plain, unit, qty) = (TextRole::Plain, TextRole::Unit, TextRole::Quantity);
    let expected: Vec<(String, TextRole)> =
        [("重さ", plain), ("2", plain), ("kg", unit), ("、速さ", plain), ("v", qty), ("は3", plain), ("m/s", unit)]
            .into_iter()
            .map(|(t, r)| (t.to_owned(), r))
            .collect();
    assert_eq!(parts, expected);
    assert!(d.settings.rules.break_before_unit);
    let d = doc(&format!("{}unitbreak = false\n{}", &FRONT[..FRONT.len() - 4], &FRONT[FRONT.len() - 4..]));
    assert!(!d.settings.rules.break_before_unit);
}

/// 傍線・打ち消し線：`\uline`・`\uwave`・`\sout` と `\textstyle` の `sideline`・`strike`（`none` で消す）。
#[test]
fn text_lines() {
    use waritsuke_core::LineStyle;
    let d = doc(&format!(
        "{FRONT}\\uline{{a}}\\uwave{{b}}\\sout{{c}}\\textstyle{{strike=wavy}}{{d}}\\uline{{\\textstyle{{sideline=none}}{{e}}}}"
    ));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let lines: Vec<_> = p.inlines.iter().map(|i| (i.style.side_line, i.style.strike)).collect();
    let (s, w) = (Some(LineStyle::Solid), Some(LineStyle::Wavy));
    assert_eq!(lines, vec![(s, None), (w, None), (None, s), (None, w), (None, None)]);
    assert!(!body_err("\\textstyle{strike=double}{a}").is_empty());
}

#[test]
fn tab_stops() {
    use waritsuke_core::{Leader, TabAlign};
    assert_eq!(body("あ\\tab い"), vec![vec![t("あ"), InlineKind::Tab, t("い")]]);
    let d = doc(&format!(
        "{FRONT}\\tabstop{{at=5zw}}\\tabstop{{at=15zw, align=end, leader=・}}\\tabstop{{at=20zw, char=., leaderimage=d.png, leaderlength=1zw, leadercut=0.5zw}}あ\\tab い\n\n次"
    ));
    let ps: Vec<&waritsuke_core::Paragraph> = d.blocks.iter().filter_map(paragraph).collect();
    let tabs = &ps[0].tabs;
    assert_eq!(tabs.len(), 3);
    assert_eq!((tabs[0].align, &tabs[0].leader), (TabAlign::Start, &None));
    assert_eq!((tabs[1].align, &tabs[1].leader), (TabAlign::End, &Some(Leader::Char('・'))));
    assert_eq!(tabs[2].align, TabAlign::Char('.'));
    assert!(matches!(&tabs[2].leader, Some(Leader::Image { object, cut: Some(_), .. }) if object.key == "d.png"));
    assert!(ps[1].tabs.is_empty(), "タブ位置は段落ごと");
    for bad in ["\\tabstop{align=end}", "\\tabstop{at=1zw, align=end, char=.}", "\\tabstop{at=1zw, leaderimage=a.png}"]
    {
        assert!(parse(&format!("{FRONT}{bad}あ")).is_err(), "{bad}");
    }
}

#[test]
fn lists() {
    use waritsuke_core::{LabelAlign, LabelContent, LabelPart, ListLabel, TcyPart};
    let d = doc(&format!(
        "{FRONT}\\begin{{enumerate}}[format=(a), gap=1zw]\\item 一\\item[※] 二\\item 三\n\n続き\\begin{{itemize}}[path=./b.png]\\item 四\\end{{itemize}}\\end{{enumerate}}\\begin{{itemize}}[mark=◆]\\item 五\\end{{itemize}}後"
    ));
    let ps: Vec<&waritsuke_core::Paragraph> = d.blocks.iter().filter_map(paragraph).collect();
    let text = |l: &ListLabel| match &l.content {
        LabelContent::Text(p) => p.iter().map(LabelPart::text).collect::<String>(),
        LabelContent::Object { object, .. } => object.key.clone(),
    };
    let labels: Vec<Option<String>> = ps.iter().map(|p| p.label().map(text)).collect();
    let s = |t: &str| Some(t.to_string());
    assert_eq!(labels, [s("(a)"), s("※"), s("(b)"), None, s("./b.png"), s("◆"), None]);
    let zw = |k: f64| Length::Zw(Scaled((k * 65536.0) as i32));
    let l0 = ps[0].label().expect("ラベル");
    assert_eq!((l0.width, l0.gap, l0.align), (zw(2.0), zw(1.0), LabelAlign::End));
    // 下げ：項目の最初の段落は外側の分（コアが自分の分を足す）、続く段落と入れ子は自分の分も。
    let starts: Vec<Length> = ps.iter().map(|p| p.style.start_indent).collect();
    assert_eq!(starts[..3], [Length::default(); 3]);
    assert_eq!((starts[3], starts[4]), (zw(3.0), zw(3.0)));
    assert_eq!((starts[5], starts[6]), (Length::default(), Length::default()));
    // 番号だけを縦中横に。
    let d = doc(&format!("{FRONT}\\begin{{enumerate}}[format=(1), tcy=true]\\item 一\\end{{enumerate}}"));
    let p = d.blocks.iter().find_map(paragraph).expect("段落");
    let Some(ListLabel { content: LabelContent::Text(parts), .. }) = p.label() else { panic!("ラベル") };
    assert_eq!(
        parts,
        &[
            LabelPart::Plain(TcyPart::Text("(".into())),
            LabelPart::TateChuYoko(vec![TcyPart::Text("1".into())]),
            LabelPart::Plain(TcyPart::Text(")".into())),
        ]
    );
    for bad in [
        "\\item 一",
        "\\begin{enumerate}[tcy=yes]",
        "\\begin{itemize}[mark=・, path=a.png]",
        "\\begin{enumerate}[format=x]",
        "\\end{itemize}",
    ] {
        assert!(parse(&format!("{FRONT}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn label_and_pageref() {
    use waritsuke_core::{LabelAlign, PageRef};
    assert_eq!(body("あ\\label{x}い"), vec![vec![t("あ"), InlineKind::Anchor("x".into()), t("い")]]);
    let b = body("\\pageref[width=2zw, align=end]{x}");
    assert_eq!(
        b[0][0],
        InlineKind::PageRef(PageRef {
            name: "x".into(),
            width: Length::Zw(Scaled(2 * 65536)),
            align: LabelAlign::End,
            tcy: false,
            format: None,
            text: None,
        })
    );
    let b = body("\\pageref[format=第一頁]{x}");
    assert!(matches!(&b[0][0], InlineKind::PageRef(r) if r.format.as_deref() == Some("第一頁")));
    for bad in
        ["\\label{}", "\\pageref{}", "\\pageref[align=left]{x}", "\\pageref[foo=1]{x}", "\\pageref[format=頁]{x}"]
    {
        assert!(parse(&format!("{FRONT}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn keep_environment() {
    let d = doc(&format!("{FRONT}前\n\n\\begin{{keep}}中\\end{{keep}}後"));
    assert!(matches!(
        d.blocks.as_slice(),
        [Block::Paragraph(_), Block::KeepStart, Block::Paragraph(_), Block::KeepEnd, Block::Paragraph(_)]
    ));
    for bad in ["\\end{keep}", "\\begin{keep}\\begin{keep}", "\\begin{quote}\\begin{keep}"] {
        assert!(parse(&format!("{FRONT}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn float_options() {
    use waritsuke_core::{Float, FloatArea};
    let d = doc(&format!("{FRONT}\\blockobject[float=spread, window=2, height=50mm]{{s.png}}"));
    let [Block::Object(o)] = d.blocks.as_slice() else { panic!("{:?}", d.blocks) };
    assert_eq!(o.float, Some(Float { area: FloatArea::Spread, window: 2, ..Float::default() }));
    let d = doc(&format!("{FRONT}\\blockobject[float=top, wrap=foreedge, headoffset=-3mm, sideoffset=1mm]{{s.png}}"));
    let [Block::Object(o)] = d.blocks.as_slice() else { panic!("{:?}", d.blocks) };
    let off = o.float.expect("浮動体").offset;
    assert!(matches!((off.head, off.side), (Length::Abs(h), Length::Abs(s)) if h.0 < 0 && s.0 > 0), "{off:?}");
    for bad in [
        "\\blockobject[float=spread, wrap=left]{s.png}",
        "\\blockobject[float=side]{s.png}",
        "\\blockobject[float=page, headoffset=1mm]{s.png}",
        "\\blockobject[headoffset=1mm]{s.png}",
    ] {
        assert!(parse(&format!("{FRONT}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn placeref() {
    let b = body("\\placeref[before=上図, after=下図, later=次ページの図]{fig}を見よ");
    let InlineKind::PlaceRef(r) = &b[0][0] else { panic!("{b:?}") };
    assert_eq!(
        (r.target.as_str(), r.before.as_str(), r.after.as_str(), r.later.as_deref(), r.earlier.as_deref()),
        ("fig", "上図", "下図", Some("次ページの図"), None)
    );
    assert!(r.name.starts_with("#placeref@"));
    for bad in
        ["\\placeref[before=上図]{fig}", "\\placeref[before=a, after=b]{}", "\\placeref[before=a, after=b, x=c]{f}"]
    {
        assert!(parse(&format!("{FRONT}{bad}")).is_err(), "{bad}");
    }
}

/// エディタのカーソルの行から段落の番号（`Mode::Preview` の `focus`）を引く：副題のある見出しは二つ、ブロックの
/// 外部オブジェクト・改ページは数えない。
#[test]
fn paragraph_of_line() {
    let body = "\\heading{level=1}題\\subtitle{副題}\n\n一つ目の\n段落。\n\n\\blockobject[lines=2]{a.png}\n\n\\newpage\n\n二つ目。\n\n\\begin{quote}\n引用。\n\\end{quote}\n\n三つ目。\n";
    let src = format!("{FRONT}{body}");
    let d = doc(&src);
    let skip = FRONT.split('\n').count() - 1;
    let line = |n: usize| {
        let start: usize = src.split('\n').take(skip + n).map(|l| l.len() + 1).sum();
        let len = src.split('\n').nth(skip + n).unwrap().len();
        d.paragraph_in(start as u32, (start + len) as u32)
    };
    let got: Vec<_> = (0..body.split('\n').count()).map(line).collect();
    // 行: 見出し（副題で二つ）、空、段落 2 行、空、図、空、改ページ、空、段落、空、引用、空、段落、末尾。
    #[rustfmt::skip]
    let want = vec![
        Some(0), None, Some(2), Some(2), None, None, None, None, None, Some(3), None,
        None, Some(4), None, None, Some(5), None,
    ];
    assert_eq!(got, want);
    assert_eq!(d.numbered_paragraphs().count(), 6);
}

/// 範囲外の値は panic せずに誤りにする（字の大きさが正でない、長さ・番号のあふれ）。
#[test]
fn out_of_range_values() {
    let with = |key: &str| parse(&FRONT.replacen("---\n", &format!("---\n{key}\n"), 1));
    assert!(with("fontsize = -12pt").is_err());
    assert!(with("fontsize = 0pt").is_err());
    assert!(with("jafontscale = -1").is_err());
    assert!(with("fontsize = 140737488355327.99999999999999999pt").is_err());
    let src = format!("{FRONT}\\begin{{enumerate}}[start=4294967295]\n\\item a\n\\item b\n\\end{{enumerate}}");
    assert!(parse(&src).is_ok());
}

fn numbering(start: u32, style: FolioStyle, order: FolioOrder) -> Numbering {
    let mut n = Numbering::default();
    (n.start, n.style, n.order) = (start, style, order);
    n
}

#[test]
fn counters_in_caption() {
    let src = format!(
        r#"{FRONT}\counterref[format=第一章]{{fig:a}}{{chapter}}\newcounter{{fig}}[chapter]
\blockobject[caption="\step[label=fig:a]{{fig}}\counter[format=図1]{{fig}}, 正面",captionside=before,captiongap=0.5zw]{{figure}}
\newcounter{{chapter}}"#
    );
    let d = doc(&src);
    assert_eq!(
        d.counters,
        [
            waritsuke_core::CounterDef::new("fig", Some("chapter".into())),
            waritsuke_core::CounterDef::new("chapter", None)
        ]
    );
    let [Block::Paragraph(p), Block::Object(o)] = &d.blocks[..] else { panic!() };
    assert!(
        matches!(&p.inlines[0].kind,InlineKind::CounterRef(r) if r.label=="fig:a" && r.counter=="chapter" && r.format=="第一章")
    );
    let c = o.caption.as_ref().unwrap();
    assert_eq!(c.side, waritsuke_core::CaptionSide::Before);
    assert_eq!(c.gap, Length::Zw(Scaled(32768)));
    let [step, number, ..] = &c.paragraph.inlines[..] else { panic!() };
    assert!(
        matches!(&step.kind, InlineKind::Step {counter,label} if counter=="fig" && label.as_deref()==Some("fig:a"))
    );
    assert!(matches!(&number.kind,InlineKind::Counter(r) if r.counter=="fig" && r.format=="図1" && r.text.is_none()));
    assert_eq!(&src[step.source.start as usize..step.source.end as usize], r"\step[label=fig:a]{fig}");
    assert!(matches!(&body(r"\counter{fig}")[0][0],InlineKind::Counter(r) if r.format=="1"));
}

#[test]
fn bad_counter_commands() {
    for cmd in [
        r"\newcounter{}",
        r"\newcounter{fig}[]",
        r"\step[format=1]{fig}",
        r"\counter[format=]{fig}",
        r"\counterref[bad=x]{a}{fig}",
        r"\blockobject[captionside=left]{a}",
        r"\blockobject[captiongap=abc]{a}",
    ] {
        assert!(!body_err(cmd).is_empty(), "{cmd}");
    }
}

/// 原稿の順（注・扉のキャプションを含む）はページを組む前に決まる。
#[test]
fn forward_reference_to_title_caption() {
    let src = format!(
        r#"{FRONT}\counterref[format=図1]{{front}}{{fig}}
\endnote{{\step{{fig}}\newcounter{{fig}}}}

\begin{{titlepage}}
\blockobject[caption="\step[label=front]{{fig}}\counter{{fig}}"]{{front}}
\end{{titlepage}}"#
    );
    let d = doc(&src);
    assert_eq!(d.counters.len(), 1);
    assert_eq!(d.numbered_paragraphs().count(), 1);
    // この試験のフォントはダミー。組版前の解決で、参照先の診断が出ないことだけ調べる。
    let l = waritsuke_core::Engine::new().layout(&d, waritsuke_core::Mode::Compile);
    assert!(!l.diagnostics.iter().any(|d| d.message.to_string().contains("参照先")));
}

#[test]
fn colors() {
    use waritsuke_core::{Color, Fill};
    let src = "---\nchars = 40\nbaselineskip = 1.75zw\nmode = unpaged\njafont = ja.otf\nfont = \"latin.otf\"\n\
               color = brand HTML:336699\npagecolor = brand!20\n---\n\
               \\textcolor{red}{a}\\textstyle{color=\"rgb:0,0,1\", opacity=0.5, stroke=brand}{b}\\colorbox[gray]{0.5}{c}\n\n\
               \\pagecolor{ivory}\n\nd\n\n\\nopagecolor\n";
    let d = doc(src);
    let rgb = |r: i32, g: i32, b: i32| Color::Srgb { r: Scaled(r), g: Scaled(g), b: Scaled(b) };
    let brand = rgb(13107, 26214, 39322); // HTML:336699
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    assert_eq!(p.inlines[0].style.fill, Some(Fill::new(rgb(65536, 0, 0))));
    let b = &p.inlines[1].style;
    assert_eq!(b.fill.as_ref().map(|f| (&f.color, f.alpha)), Some((&rgb(0, 0, 65536), Scaled(32768))));
    let stroke = b.stroke.as_ref().unwrap();
    assert_eq!((&stroke.color, stroke.width), (&brand, Length::Em(Scaled(65536 * 3 / 100))));
    assert_eq!(p.inlines[2].style.background, Some(Fill::new(Color::Gray(Scaled(32768)))));
    // フロントマターの地の色は定義した色を白と混ぜたもの。
    assert!(matches!(d.settings.page.color.as_ref().map(|f| &f.color), Some(Color::Srgb { .. })));
    assert!(matches!(d.blocks[1], Block::PageColor(Some(_))));
    assert!(matches!(d.blocks.last(), Some(Block::PageColor(None))));
}

#[test]
fn specials() {
    use waritsuke_core::{Special, SpecialRole};
    let front = FRONT.replacen("mode = unpaged\n", "mode = unpaged\nscriptlang = javascript\n", 1);
    let d = doc(&format!(
        "{front}前\\href{{https://example.com}}{{リンク\\mark[索引]{{内}}}}後\n\n\
         \\begin{{special}}[role=script, lang=lua]{{s1}}\n一\n\n二\n\\end{{special}}\n\n\
         \\special[role=x-note]{{k}}{{三}}"
    ));
    assert_eq!(d.script_lang.as_deref(), Some("javascript"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let spans: Vec<(std::ops::Range<usize>, &Special)> =
        p.spans.iter().map(|s| (s.range.clone(), &s.special)).collect();
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert_eq!(spans[1].1, &Special::new(SpecialRole::Link, "https://example.com"));
    assert_eq!(spans[0].1, &Special::new(SpecialRole::Mark, "索引"));
    assert!(spans[1].0.start <= spans[0].0.start && spans[0].0.end <= spans[1].0.end);
    assert_eq!(d.spans.len(), 1);
    assert_eq!(d.spans[0].range, 1..3);
    assert_eq!(d.spans[0].special.role, SpecialRole::Script { lang: Some("lua".into()) });
    let Block::Paragraph(last) = d.blocks.last().unwrap() else { panic!() };
    assert_eq!(last.spans[0].special.role, SpecialRole::Custom("x-note".into()));
    // 段落をまたぐ中身と、閉じない環境は誤り。
    assert!(!body_err("\\href{u}{a\n\nb}").is_empty());
    assert!(!body_err("\\begin{special}[role=mark]{k}\na").is_empty());
    assert!(!body_err("\\special[lang=js]{k}{a}").is_empty());
    // 注の本文の中の節。
    let d = doc(&format!("{FRONT}本文\\endnote{{注の\\href{{u}}{{リンク}}}}"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let note = p.inlines.iter().find_map(|i| match &i.kind {
        waritsuke_core::InlineKind::Note(n) => Some(n),
        _ => None,
    });
    assert_eq!(note.expect("注").body[0].spans[0].special, Special::new(SpecialRole::Link, "u"));
}

#[test]
fn object_media_descent_and_disc_objects() {
    let p = body(
        "a\\object[media=svg, descent=0.3zw]{f.svg}b\\disc{\\object[length=1zw]{plus.svg}}{\\object{plus.svg}x}{}c",
    );
    let InlineKind::Object(o) = &p[0][1] else { panic!("{:?}", p[0]) };
    assert_eq!(o.object.media.as_deref(), Some("svg"));
    assert_eq!(o.descent, Some(Length::Zw(Scaled(19661))));
    let InlineKind::Discretionary { pre, post, .. } = &p[0][3] else { panic!("{:?}", p[0]) };
    assert!(matches!(pre.as_slice(), [DiscPart::Object(_)]));
    assert!(matches!(post.as_slice(), [DiscPart::Object(_), DiscPart::Text(t)] if t == "x"));
    assert!(!body_err("\\object[descent=1zw, wrap=around]{f}").is_empty());
    assert!(!body_err("\\disc{\\textbf{a}}{}{}").is_empty());
}

#[test]
fn code() {
    use waritsuke_core::{FontFeature, JaWidth};
    let front = FRONT.replacen("mode = unpaged\n", "mode = unpaged\ncodefamily = mono\n", 1);
    let d = doc(&format!(
        "{front}前\\code{{a -> {{b}}}}後\n\n\
         \\begin{{code}}[lang=rust, numbers=1, jawidth=double, wrap=false, features=+calt]\n\
         fn main() {{\n\t\\x\n}}\n\\end{{code}}\n\n後ろ"
    ));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    let code = p.inlines.iter().find(|i| matches!(&i.kind, InlineKind::Text(t) if t == "a -> {b}")).expect("\\code");
    assert_eq!(code.style.family, "mono");
    assert!(code.style.features.contains(&FontFeature::new(b"liga", 0)));
    let Block::Code(c) = &d.blocks[1] else { panic!("{:?}", d.blocks[1]) };
    assert_eq!(c.lang.as_deref(), Some("rust"));
    assert_eq!(c.lines.len(), 3);
    assert_eq!(c.lines[1].inlines[0].kind, InlineKind::Text("\t\\x".into()));
    assert_eq!((c.style.line_numbers, c.style.ja_width, c.style.wrap), (Some(1), JaWidth::Double, false));
    assert_eq!(c.style.family, "mono");
    assert_eq!(c.style.features.last(), Some(&FontFeature::new(b"calt", 1)));
    assert!(matches!(&d.blocks[2], Block::Paragraph(_)));
    assert!(!body_err("\\begin{code}\nx").is_empty());
    assert!(!body_err("\\begin{code}[jawidth=wide]\nx\n\\end{code}").is_empty());
    assert!(!body_err("\\textstyle{features=+toolong}{a}").is_empty());
}

#[test]
fn table() {
    use waritsuke_core::{CellAlign, ColumnWidth, Direction, TablePlacement};
    let d = doc(&format!(
        "{FRONT}前\n\n\
         \\begin{{table}}[cols=\"hl . p{{3zw}} x{{2}}\", caption=\"表の\\ruby{{題}}{{だい}}\", place=keep, dir=tate]\n\
         \\corner{{列}}{{行}} & 値 & 幅 & 比 \\\\\n\
         甲 & 1.5 & \\cell[cols=2, valign=top, diag=down]{{二段落\n\n目}} \\\\\n\
         \\hline\n\
         乙 & 12.25 & a & b \\\\\n\
         \\end{{table}}\n\n後ろ"
    ));
    let Block::Table(t) = &d.blocks[1] else { panic!("{:?}", d.blocks[1]) };
    assert_eq!(t.columns.len(), 4);
    assert!(t.columns[0].header);
    assert_eq!(t.columns[1].align, CellAlign::Char('.'));
    assert!(matches!(t.columns[2].width, ColumnWidth::Fixed(_)));
    assert_eq!(t.columns[3].width, ColumnWidth::Ratio(2));
    assert_eq!((t.head.len(), t.body.len(), t.body[0].len(), t.body[1].len()), (1, 2, 1, 1));
    assert!(t.head[0].cells[0].corner.is_some());
    let c = &t.body[0][0].cells[2];
    assert_eq!((c.col_span, c.blocks.len()), (2, 2));
    assert!(c.rules.down.is_some());
    assert!(t.caption.is_some());
    assert_eq!(t.placement, TablePlacement::Keep);
    assert_eq!(t.style.direction, Some(Direction::Tate));
    assert!(matches!(&d.blocks[2], Block::Paragraph(_)));
    // 入れ子の表（`\cell` の中にも、こまにそのままにも書ける）。中の `&`・`\\` は外の表を分けない。
    let d = doc(&format!(
        "{FRONT}\\begin{{table}}\n\
         外 & 側 \\\\\n\
         \\cell{{前\n\n\\begin{{table}}\na & b \\\\\nc & d \\\\\n\\end{{table}}}} & \
         \\begin{{table}}[head=0]\ne & f \\\\\n\\end{{table}} \\\\\n\
         \\end{{table}}\n\n後ろ"
    ));
    let Block::Table(t) = &d.blocks[0] else { panic!("{:?}", d.blocks[0]) };
    assert_eq!((t.head.len(), t.body.len(), t.body[0].len(), t.body[0][0].cells.len()), (1, 1, 1, 2));
    let cell = &t.body[0][0].cells[0];
    assert!(matches!(&cell.blocks[..], [Block::Paragraph(_), Block::Table(_)]), "{:?}", cell.blocks);
    let Block::Table(inner) = &t.body[0][0].cells[1].blocks[0] else { panic!() };
    assert_eq!((inner.head.len(), inner.body[0].len(), inner.body[0][0].cells.len()), (0, 1, 2));
    assert!(matches!(&d.blocks[1], Block::Paragraph(_)));
    // こまの中のコードブロックの `\end{table}` は、表の終わりにしない。
    let d = doc(&format!(
        "{FRONT}\\begin{{table}}\n\
         a & \\cell{{\\begin{{code}}\nx = \"\\end{{table}}\";\n\\end{{code}}}} \\\\\n\
         \\end{{table}}\n\n後ろ"
    ));
    let Block::Table(t) = &d.blocks[0] else { panic!("{:?}", d.blocks[0]) };
    assert!(matches!(&t.head[0].cells[1].blocks[..], [Block::Code(_)]), "{:?}", t.head[0].cells[1].blocks);
    assert!(matches!(&d.blocks[1], Block::Paragraph(_)));
    assert!(!body_err("\\begin{table}\na & b\n").is_empty());
    assert!(!body_err("\\begin{table}[cols=q]\na\n\\end{table}").is_empty());
    assert!(!body_err("\\begin{table}\n\\cell[cols=0]{a}\n\\end{table}").is_empty());
}

/// 論文の部品：カウンタの縦中横、表題の欄・要旨（段抜き）、定理・証明、手書きの参考文献。
#[test]
fn paper_parts() {
    use waritsuke_core::{InlineKind, LabelContent, LabelPart};
    // カウンタの縦中横。
    let d = doc(&format!("{FRONT}\\newcounter{{図}}\\step{{図}}図\\counter[tcy=true]{{図}}"));
    let Block::Paragraph(p) = &d.blocks[0] else { panic!() };
    assert!(p.inlines.iter().any(|i| matches!(&i.kind, InlineKind::Counter(c) if c.tcy)));
    assert!(!body_err("\\step[tcy=true]{a}").is_empty(), "`\\step` に tcy はない");

    // 表題の欄と要旨：段抜きの引用。要旨の題は既定で「要旨」。
    let d = doc(&format!(
        "{FRONT}\\begin{{titleblock}}表題\n\n著者\\end{{titleblock}}\\begin{{abstract}}本文\\end{{abstract}}\\begin{{abstract}}[title=]本文\\end{{abstract}}"
    ));
    let quotes: Vec<_> = d.blocks.iter().filter_map(|b| if let Block::Quote(q) = b { Some(q) } else { None }).collect();
    assert_eq!(quotes.len(), 3);
    assert!(quotes.iter().all(|q| q.span));
    assert_eq!(quotes[0].paragraphs().count(), 2);
    assert_eq!(quotes[0].paragraphs().next().unwrap().style.align, waritsuke_core::Align::Center);
    assert_eq!(quotes[1].paragraphs().count(), 2, "題と本文");
    assert_eq!(quotes[1].paragraphs().next().unwrap().inlines[0].kind, t("要旨"));
    assert_eq!(quotes[2].paragraphs().count(), 1, "題なし");
    assert!(!body_err("\\begin{abstract}a\\end{quote}").is_empty());

    // 定理：見出し（語・番号・注記・全角の空き）を最初の段落の頭に置き、字下げしない。証明は行末に □。
    let d = doc(&format!(
        "{FRONT}\\newtheorem{{thm}}{{定理}}\\newtheorem[counter=thm]{{lem}}{{補題}}\
         \\begin{{thm}}[title=主定理, label=main]内容\\end{{thm}}\\begin{{lem}}次\\end{{lem}}\
         \\begin{{proof}}明らか。\n\n続き\\end{{proof}}"
    ));
    let paras: Vec<_> = d.blocks.iter().filter_map(paragraph).collect();
    let kinds = |n: usize| paras[n].inlines.iter().map(|i| i.kind.clone()).collect::<Vec<_>>();
    let k = kinds(0);
    assert_eq!(k[0], t("定理"));
    assert!(matches!(&k[1], InlineKind::Step { counter, label: Some(l) } if counter == "thm" && l == "main"));
    assert!(matches!(&k[2], InlineKind::Counter(c) if c.counter == "thm"));
    assert_eq!(k[3], t("（主定理）"));
    assert!(matches!(k[4], InlineKind::Kern(_)));
    assert_eq!(k[5], t("内容"));
    assert_eq!(paras[0].style.first_indent, Some(waritsuke_core::Length::default()));
    assert!(paras[0].inlines[0].style.weight > paras[0].inlines[5].style.weight, "見出しは太字");
    let k = kinds(1);
    assert!(matches!(&k[1], InlineKind::Step { counter, .. } if counter == "thm"), "番号を共有");
    assert_eq!(kinds(2)[0], t("証明"));
    let last = kinds(3);
    assert_eq!(last[last.len() - 2..], [InlineKind::Fill, t("□")], "最後の段落の行末に □");
    assert_eq!(d.counters.iter().filter(|c| c.name == "thm").count(), 1);
    assert!(!body_err("\\begin{thm}a\\end{thm}").is_empty(), "決めていない環境");
    assert!(!body_err("\\newtheorem{thm}{定理}\\begin{thm}a").is_empty(), "閉じていない");

    // 参考文献：引用は一覧より前にも書ける。番号順は「[1, 2]」、著者・年は「（山田 2020）」。
    let d = doc(&format!(
        "{FRONT}\\cite{{a,b}}\\cite[p. 3]{{a}}\\cite{{y}}\n\n\
         \\begin{{thebibliography}}\\bibitem{{a}}文献A\\bibitem{{b}}文献B\\end{{thebibliography}}\
         \\begin{{thebibliography}}[style=author]\\bibitem[山田 2020]{{y}}山田太郎\\end{{thebibliography}}"
    ));
    let paras: Vec<_> = d.blocks.iter().filter_map(paragraph).collect();
    let cites: Vec<_> = paras[0].inlines.iter().map(|i| i.kind.clone()).collect();
    assert_eq!(cites, vec![t("[1, 2]"), t("[1, p. 3]"), t("（山田 2020）")]);
    let label = |n: usize| match &paras[n].inlines[0].kind {
        InlineKind::ListLabel(l) => match &l.content {
            LabelContent::Text(parts) => parts.iter().map(LabelPart::text).collect::<String>(),
            c => panic!("{c:?}"),
        },
        k => panic!("{k:?}"),
    };
    assert_eq!((label(1), label(2)), ("[1]".into(), "[2]".into()));
    assert_eq!(
        paras[3].style.first_indent,
        Some(waritsuke_core::Length::Zw(waritsuke_core::Scaled(-65536))),
        "ぶら下げ"
    );
    assert!(!body_err("\\cite{z}").is_empty(), "ない鍵");
    assert!(
        !body_err("\\begin{thebibliography}\\bibitem{a}x\\bibitem{a}y\\end{thebibliography}").is_empty(),
        "鍵が二度"
    );
    assert!(!body_err("\\begin{thebibliography}[style=author]\\bibitem{a}x\\end{thebibliography}").is_empty());
}

/// ブロックの入れ子：引用の中の引用・コードブロック・表・空き行・区切り、箇条書きの項目の中のブロック（項目の
/// 下げの引用に包む）、囲み（`framed` と `quote` の `frame`）、区切り（`\separator`）。
#[test]
fn nested_blocks() {
    use waritsuke_core::{Color, Frame, Separator, Sp};
    let blocks = |text: &str| doc(&format!("{FRONT}{text}")).blocks;
    let b = blocks(
        "\\begin{quote}外\\begin{quote}[start=1zw]内\\end{quote}\\blankline\\begin{code}\nx\n\\end{code}\\separator\\end{quote}",
    );
    assert_eq!(b.len(), 1);
    let Block::Quote(q) = &b[0] else { panic!("{b:?}") };
    assert!(matches!(q.blocks[0], Block::Paragraph(_)));
    assert!(matches!(&q.blocks[1], Block::Quote(i) if i.start_indent == Length::Zw(Scaled(65536))));
    assert!(matches!(q.blocks[2], Block::BlankLines(1)));
    assert!(matches!(q.blocks[3], Block::Code(_)));
    assert!(matches!(q.blocks[4], Block::Separator(_)));
    assert_eq!(q.paragraphs().count(), 2);

    // 箇条書きの項目の中のコードブロックと引用：項目の下げ（2zw + 0.5zw）の引用に包む。引用の中の段落には箇条書きの
    // 下げを足さない。
    let b = blocks(
        "\\begin{enumerate}\\item 項目\\begin{code}\nx\n\\end{code}\\begin{quote}[start=0zw]引\\end{quote}\\end{enumerate}",
    );
    let wrapped: Vec<_> = b[1..]
        .iter()
        .map(|x| match x {
            Block::Quote(w) => (w.start_indent, w.blocks.len()),
            x => panic!("{x:?}"),
        })
        .collect();
    assert_eq!(wrapped, vec![(Length::Zw(Scaled(5 * 32768)), 1); 2]);
    let Block::Quote(w) = &b[2] else { panic!() };
    let Block::Quote(inner) = &w.blocks[0] else { panic!() };
    assert_eq!(inner.paragraphs().next().unwrap().style.start_indent, Length::default());

    // 囲み。
    let b =
        blocks("\\begin{framed}囲\\end{framed}\\begin{quote}[rule=none, background=red, padding=1zw]背\\end{quote}");
    let Block::Quote(f) = &b[0] else { panic!() };
    assert_eq!((f.frame.as_ref(), f.size, f.start_indent), (Some(&Frame::default()), Scaled::ONE, Length::default()));
    let Block::Quote(g) = &b[1] else { panic!() };
    let g = g.frame.as_ref().expect("囲み");
    assert_eq!((g.rule.is_none(), g.padding), (true, Length::Zw(Scaled(65536))));
    assert!(g.background.is_some());

    // 区切り。
    let b = blocks("前\\separator[lines=2, length=5zw, rule=1pt]後\\separator[rule=none]");
    let Block::Separator(s) = &b[1] else { panic!("{b:?}") };
    assert_eq!((s.lines, s.length), (2, Length::Zw(Scaled(5 * 65536))));
    assert_eq!(s.rule.as_ref().map(|r| (r.color.clone(), r.width)), Some((Color::BLACK, Length::Abs(Sp(65536)))));
    assert_eq!(b[3], Block::Separator(Separator { rule: None, ..Separator::default() }));
    assert!(!body_err("\\separator[lines=0]").is_empty());
    assert!(!body_err("\\begin{framed}a\\end{quote}").is_empty());
}

/// 定義リスト（`description`）と `\url`：見出し語は太字で段落の先頭に置き、後ろに `gap` の空き。項目の最初の段落は
/// 一行目を `width` だけ出し、続く段落は `width` だけ下げる。`\url` は URL の役割の字を、リンクの構造の節で包む。
#[test]
fn description_and_url() {
    use waritsuke_core::{FontWeight, Special, SpecialRole, TextRole};
    let blocks = |text: &str| doc(&format!("{FRONT}{text}")).blocks;
    let b = blocks("\\begin{description}[width=3zw, gap=1zw]\\item[語] 説明\n\n続き\\end{description}");
    let p = paragraph(&b[0]).expect("段落");
    assert_eq!(p.inlines[0].kind, t("語"));
    assert_eq!(p.inlines[0].style.weight, FontWeight::BOLD);
    assert_eq!(p.inlines[1].kind, InlineKind::Kern(Length::Zw(Scaled(65536))));
    assert_eq!(p.inlines[2].kind, t("説明"));
    assert_eq!(p.inlines[2].style.weight, FontWeight(400));
    assert_eq!(
        (p.style.start_indent, p.style.first_indent),
        (Length::Zw(Scaled(3 * 65536)), Some(Length::Zw(Scaled(-3 * 65536))))
    );
    let q = paragraph(&b[1]).expect("段落");
    assert_eq!((q.style.start_indent, q.style.first_indent), (Length::Zw(Scaled(3 * 65536)), None));
    assert!(!body_err("\\begin{description}\\item 語\\end{description}").is_empty(), "見出し語がない");

    let b = blocks("見よ \\url{https://example.org/a_%b#c} 。");
    let p = paragraph(&b[0]).expect("段落");
    let k = p.inlines.iter().position(|i| i.kind == t("https://example.org/a_%b#c")).expect("URL の字");
    assert_eq!(p.inlines[k].style.role, TextRole::Url);
    assert_eq!(p.spans.len(), 1);
    assert_eq!(
        (p.spans[0].range.clone(), &p.spans[0].special),
        (k..k + 1, &Special::new(SpecialRole::Link, String::from("https://example.org/a_%b#c")))
    );
}

/// 目次・索引・行番号：`\tableofcontents`・見出しの `toc`・`\index`（makeindex の形）・`\printindex`、
/// フロントマターの `linenumbers`。
#[test]
fn contents_index_line_numbers() {
    use waritsuke_core::{IndexEntry, IndexTerm, Leader, LineNumbers, PageMode};
    let blocks = |text: &str| doc(&format!("{FRONT}{text}")).blocks;
    let b = blocks(
        "\\tableofcontents[depth=2, leader=・]\\heading{level=1, toc=false}題\\printindex[groups=false, latin=before]",
    );
    let Block::Contents(c) = &b[0] else { panic!("{b:?}") };
    assert_eq!((c.depth, &c.leader), (2, &Some(Leader::Char('・'))));
    let Block::Heading(h) = &b[1] else { panic!() };
    assert!(!h.contents);
    let Block::Index(i) = &b[2] else { panic!() };
    assert_eq!((i.groups, i.latin_first), (false, true));
    let b = blocks("本\\index{とうけい@統計!きじゅつ@記述統計}文\\index{Unicode}");
    let p = paragraph(&b[0]).expect("段落");
    let entries: Vec<&IndexEntry> =
        p.inlines.iter().filter_map(|i| if let InlineKind::IndexEntry(e) = &i.kind { Some(e) } else { None }).collect();
    let term = |k: &str, t: &str| IndexTerm { key: k.into(), text: t.into() };
    assert_eq!(entries[0].path, vec![term("とうけい", "統計"), term("きじゅつ", "記述統計")]);
    assert_eq!(entries[1].path, vec![term("", "Unicode")]);
    for bad in [
        "\\index{よみ@}",
        "\\tableofcontents[depth=0]",
        "\\tableofcontents[leader=ab]",
        "\\begin{quote}\\printindex\\end{quote}",
    ] {
        assert!(!body_err(bad).is_empty(), "{bad}");
    }

    let paged = |extra: &str| {
        let src = format!(
            "---\ndirection = yoko\njafont = ja.otf\nfont = latin.otf\npaper = 148mm x 210mm\nchars = 30\nleading = 0.75zw\nlines = 20\nhead = 20mm\ngutter = 20mm\n{extra}---\n本文"
        );
        parse(&src).map(|m| {
            let d = m.into_document(|f| Ok::<_, ()>(waritsuke_core::FontData::new(spec_bytes(f)))).unwrap();
            match d.settings.page.mode {
                PageMode::Paged { pagination, .. } => pagination.line_numbers,
                _ => panic!("ページあり"),
            }
        })
    };
    assert_eq!(paged("").unwrap(), None);
    let n = paged("linenumbers = step=1, restart=document, gap=2zw\n").unwrap().expect("行番号");
    let d = LineNumbers::default();
    assert_eq!((n.step, n.per_page, n.size, n.gap), (1, false, d.size, Length::Zw(Scaled(2 * 65536))));
    assert_eq!(paged("linenumbers = none\n").unwrap(), None);
    assert!(paged("linenumbers = step=0\n").is_err());
}

#[test]
fn formula_syntax() {
    let src = "<math>\n  <mtext>\\alpha {a}  b</mtext>\n</math>";
    let p = body(&format!(r#"\formula[alt="a,b", display=true]{{{src}}}\formula{{x}}"#));
    assert_eq!(
        p[0],
        [
            InlineKind::Formula(waritsuke_core::Formula {
                source: src.into(),
                alt: "a,b".into(),
                display: true,
                lines: None
            }),
            InlineKind::Formula(waritsuke_core::Formula { source: "x".into(), ..Default::default() }),
        ]
    );
    let nested = r"\begin{quote}
\formula{x}
\end{quote}

\begin{table}
\formula{x} & \formula{y}
\end{table}";
    let d = doc(&format!("{FRONT}{nested}"));
    assert!(matches!(&d.blocks[..], [Block::Quote(_), Block::Table(_)]));
    assert!(d.settings.fonts.math.is_none());
    let front = FRONT.replace("chars =", "mathfont = math.otf\nchars =");
    assert_eq!(doc(&front).settings.fonts.math.unwrap().bytes(), b"math.otf");
    for bad in ["alt=a,alt=b", "display=true,display=false", "unknown=1", "display=yes"] {
        assert!(!body_err(&format!("\\formula[{bad}]{{x}}")).is_empty());
    }
}

#[test]
fn formula_tex() {
    let parsed = body(r"\formula[mode=tex, lines=2, display=true]{\sum_{k=1}^n \frac{x_k}{\sqrt{2}}}");
    let [InlineKind::Formula(f)] = &parsed[0][..] else { panic!() };
    assert_eq!(f.lines, Some(2));
    assert!(f.display);
    for element in ["<math", "<munderover", "<mfrac", "<msub", "<msqrt"] {
        assert!(f.source.contains(element), "{}", f.source);
    }
    assert_eq!(f.alt, r"\sum_{k=1}^n \frac{x_k}{\sqrt{2}}");
    let comparison = body(r"\formula[mode=tex]{a < b \& \text{a < b}}");
    let [InlineKind::Formula(f)] = &comparison[0][..] else { panic!() };
    assert!(f.source.contains("<mo>&lt;</mo>"));
    assert!(f.source.contains("<mi>&amp;</mi>"));
    assert!(f.source.contains("<mtext>a &lt; b</mtext>"));
    for opts in ["mode=other", "mode=tex,mode=tex", "lines=0", "lines=-1", "lines=1,lines=2"] {
        assert!(!body_err(&format!("\\formula[{opts}]{{x}}")).is_empty());
    }
    assert!(!body_err(r"\formula[mode=tex]{\notacommand}").is_empty());
}
