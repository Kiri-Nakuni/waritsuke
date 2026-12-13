//! フロントマター（文書ごとの設定）。
//!
//! 原稿の先頭の `---` の行から次の `---` の行までを、`key = value` の行として読む（TOML の部分集合）。
//! 値は引用符で囲んでも囲まなくてもよい。`#` から行末までは注釈。

use crate::Lang;
use waritsuke_core::{
    Align, Binding, BracketOverhang, Columns, Direction, FamilyLink, FolioMark, FolioOrder, FolioPosition, FolioStyle,
    GroupRubySpacing, HeadingLineGap, JukugoMethod, KinsokuLevel, Length, LineBreaking, LineSpacing, MarkPlacement,
    NoteNumberStyle, NoteReset, NoteSettings, NoteStyle, Numbering, PageMode, Pagination, PaperSize, ParallelArea,
    Reduction, RubyLineEdge, RubyOverhang, RubyPosition, RubyReach, Rules, Scaled, Script, SidenoteSide, SourceSpan,
    Sp, TcyFit,
};

use crate::ParseError;
use crate::body::BodyDefaults;
use crate::dimen::{parse_abs, parse_length, parse_scaled};
use crate::fonts::{FaceSpec, FontSpec, RuleSpec, parse_face, parse_font, parse_rule, parse_rules};
use crate::heading::HeadingLevels;

/// フロントマターの内容。フォントは指定（パスか名前）のまま持ち、文書を作るときに読み込む。
#[derive(Debug)]
pub(crate) struct FrontMatter {
    pub lang: Lang,
    pub direction: Direction,
    pub font_size: Sp,
    pub ja_font_scale: Scaled,
    pub mode: PageMode,
    pub chars_per_line: u32,
    pub line_spacing: LineSpacing,
    pub rules: Rules,
    pub focus_breaking: LineBreaking,
    pub notes: NoteSettings,
    pub body: BodyDefaults,
    pub ja_font: FontSpec,
    pub latin_font: FontSpec,
    pub math_font: Option<FontSpec>,
    pub overrides: Vec<RuleSpec>,
    pub fallback: Vec<RuleSpec>,
    pub faces: Vec<FaceSpec>,
    pub links: Vec<FamilyLink>,
    /// ページの地の色（`pagecolor`）。
    pub page_color: Option<waritsuke_core::Color>,
    /// スクリプトの節の既定の言語の名前（`scriptlang`）。
    pub script_lang: Option<String>,
}

/// 原稿を、フロントマターと本文に分けて読む。戻り値の `usize` は本文の始まりのバイト位置。
pub(crate) fn parse(src: &str) -> Result<(FrontMatter, usize), Vec<ParseError>> {
    let mut lines = LineIter { src, pos: 0 };
    if !matches!(lines.next(), Some((_, "---"))) {
        return Err(vec![ParseError::new(0, 0, "原稿の先頭にフロントマター（`---` の行）がない")]);
    }
    let mut raw = Raw::default();
    let mut errors = Vec::new();
    let body_start = loop {
        let Some((start, line)) = lines.next() else {
            return Err(vec![ParseError::new(0, 3, "フロントマターの終わりの `---` の行がない")]);
        };
        if line == "---" {
            break lines.pos;
        }
        if let Err(e) = raw.read_line(start, line) {
            errors.push(e);
        }
    };
    let span = SourceSpan { start: 0, end: body_start as u32 };
    let front = raw.finish(span, &mut errors);
    if errors.is_empty() { Ok((front, body_start)) } else { Err(errors) }
}

/// 行の始まりの位置と、行の中身（行末の空白と改行を除く）を返す。
struct LineIter<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Iterator for LineIter<'a> {
    type Item = (usize, &'a str);
    fn next(&mut self) -> Option<(usize, &'a str)> {
        let rest = self.src.get(self.pos..).filter(|r| !r.is_empty())?;
        let start = self.pos;
        let len = rest.find('\n').map_or(rest.len(), |i| i + 1);
        self.pos += len;
        Some((start, rest[..len].trim_end()))
    }
}

/// 読んだ値。すべて省略可能な状態で持ち、`finish` で既定値を補って必須の値を確かめる。
#[derive(Default)]
struct Raw {
    lang: Option<Lang>,
    direction: Option<Direction>,
    font_size: Option<Sp>,
    ja_font_scale: Option<Scaled>,
    paged: Option<bool>,
    paper: Option<PaperSize>,
    lines: Option<u32>,
    head: Option<Sp>,
    gutter: Option<Sp>,
    binding: Option<Binding>,
    first_page: Option<u32>,
    /// `linenumbers`（`none` は `Some(None)`）。
    line_numbers: Option<Option<waritsuke_core::LineNumbers>>,
    folio_start: Option<u32>,
    folio_style: Option<FolioStyle>,
    folio_order: Option<FolioOrder>,
    folio_positions: Option<Vec<FolioPosition>>,
    folio_size: Option<Scaled>,
    folio_distance: Option<Length>,
    folio_indent: Option<Length>,
    rev_folio_positions: Option<Vec<FolioPosition>>,
    rev_folio_start: Option<u32>,
    columns: Option<u32>,
    column_gap: Option<Length>,
    column_balance: Option<bool>,
    chars: Option<u32>,
    pitch: Option<Length>,
    leading: Option<Length>,
    ja_font: Option<FontSpec>,
    latin_font: Option<FontSpec>,
    math_font: Option<FontSpec>,
    overrides: Vec<RuleSpec>,
    fallback: Option<Vec<RuleSpec>>,
    faces: Vec<FaceSpec>,
    links: Vec<FamilyLink>,
    /// 定義した色（`color = 名前 値`。書いた順に、前の定義を使える）。
    colors: crate::color::ColorTable,
    page_color: Option<waritsuke_core::Color>,
    script_lang: Option<String>,
    code_family: Option<String>,
    kinsoku: Option<KinsokuLevel>,
    indent: Option<Length>,
    hanging: Option<bool>,
    focus_breaking: Option<LineBreaking>,
    reduction: Option<Reduction>,
    adjust: Option<waritsuke_core::LineAdjust>,
    restore_iteration: Option<bool>,
    ruby_position: Option<RubyPosition>,
    ruby_katakana: Option<bool>,
    jukugo: Option<JukugoMethod>,
    tcy: Option<TcyFit>,
    widow: Option<u32>,
    figure_lines: Option<u32>,
    figure_lines_penalty: Option<u32>,
    hyphenate: Option<bool>,
    connect_dashes: Option<bool>,
    break_before_unit: Option<bool>,
    heading_gap: Option<HeadingLineGap>,
    heading_even_end: Option<bool>,
    /// 段落のそろえの既定（`align`）。
    align: Option<Align>,
    /// `heading1`〜`heading9`（確かめてある）。
    heading_levels: [Option<String>; 9],
    ruby_overhang: Option<RubyOverhang>,
    ruby_bracket: Option<BracketOverhang>,
    jukugo_reach: Option<RubyReach>,
    group_ruby: Option<GroupRubySpacing>,
    group_ruby_ends: Option<RubyReach>,
    ruby_line_edge: Option<RubyLineEdge>,
    /// `Some(None)` は `none`（空けない）。
    warichu_gap: Option<Option<Length>>,
    /// 脚注・後注・傍注・頭注の順。
    notes: [RawNote; 4],
    /// 並列注の領域（`parallelarea`・`sidenoteside`・`parallelchars`・`parallelgap`）。
    parallel_area: Option<ParallelArea>,
    sidenote_side: Option<SidenoteSide>,
    parallel_chars: Option<u32>,
    parallel_gap: Option<Length>,
}

/// 注の一つの種類の設定（`footnote…`・`endnote…`・`sidenote…`・`headnote…` のキー）。
#[derive(Default)]
struct RawNote {
    mark: Option<MarkPlacement>,
    number: Option<NoteNumberStyle>,
    prefix: Option<String>,
    suffix: Option<String>,
    reset: Option<NoteReset>,
    size: Option<Scaled>,
    leading: Option<Length>,
    indent: Option<Length>,
}

impl RawNote {
    /// `key` の種類の名前の後ろ（`mark` など）と値を読む。知らない名前なら `None`。
    fn read(&mut self, name: &str, key: &str, value: &str) -> Option<Result<(), String>> {
        let dup = || format!("`{key}` が二度指定された");
        Some(match name {
            "mark" => {
                choose(key, value, &[("inline", MarkPlacement::Inline), ("interlinear", MarkPlacement::Interlinear)])
                    .and_then(|v| set_once(&mut self.mark, v, dup))
            }
            "number" => choose(
                key,
                value,
                &[
                    ("arabic", NoteNumberStyle::Arabic),
                    ("kanji", NoteNumberStyle::Kanji),
                    ("asterisks", NoteNumberStyle::Asterisks),
                    ("symbols", NoteNumberStyle::Symbols),
                ],
            )
            .and_then(|v| set_once(&mut self.number, v, dup)),
            "prefix" => set_once(&mut self.prefix, value.to_string(), dup),
            "suffix" => set_once(&mut self.suffix, value.to_string(), dup),
            "reset" => match value {
                "document" => set_once(&mut self.reset, NoteReset::Document, dup),
                v => match v.parse::<u8>() {
                    Ok(level) if level >= 1 => set_once(&mut self.reset, NoteReset::Heading(level), dup),
                    _ => Err(format!("`{key}` は `document` か見出しの段（1 以上の整数）：`{value}`")),
                },
            },
            "size" => match parse_scaled(value) {
                Ok(k) if k.0 > 0 => set_once(&mut self.size, k, dup),
                Ok(_) => Err(format!("`{key}` は正の数：`{value}`")),
                Err(e) => Err(e),
            },
            "leading" => parse_length(value).and_then(|l| set_once(&mut self.leading, l, dup)),
            "indent" => parse_length(value).and_then(|l| set_once(&mut self.indent, l, dup)),
            _ => return None,
        })
    }

    /// 組方向の既定に重ねる。
    fn apply(self, base: &mut NoteStyle) {
        let n = &mut base.numbering;
        n.style = self.number.unwrap_or(n.style);
        n.prefix = self.prefix.unwrap_or(std::mem::take(&mut n.prefix));
        n.suffix = self.suffix.unwrap_or(std::mem::take(&mut n.suffix));
        n.reset = self.reset.unwrap_or(n.reset);
        base.mark = self.mark.unwrap_or(base.mark);
        base.size = self.size.unwrap_or(base.size);
        base.leading = self.leading.or(base.leading);
        base.indent = self.indent.unwrap_or(base.indent);
    }
}

/// 一度だけ指定できる値を入れる（[`put`] の、誤りを文字列で返すもの）。
fn set_once<T>(slot: &mut Option<T>, v: T, dup: impl FnOnce() -> String) -> Result<(), String> {
    if slot.replace(v).is_some() { Err(dup()) } else { Ok(()) }
}

impl Raw {
    /// 組版の規則。書いていないものは `Rules::default()` のまま。
    fn rules(&self) -> Rules {
        let mut r = Rules::default();
        r.kinsoku = self.kinsoku.unwrap_or_default();
        r.indent = self.indent.unwrap_or(r.indent);
        r.hanging = self.hanging.unwrap_or(false);
        r.reduction = self.reduction.unwrap_or_default();
        r.adjust = self.adjust.unwrap_or_default();
        r.restore_iteration_mark = self.restore_iteration.unwrap_or(false);
        let ruby = &mut r.ruby;
        ruby.position = self.ruby_position.unwrap_or_default();
        ruby.overhang_katakana = self.ruby_katakana.unwrap_or(true);
        ruby.jukugo = self.jukugo.unwrap_or_default();
        ruby.overhang = self.ruby_overhang.unwrap_or_default();
        ruby.opening_bracket = self.ruby_bracket.unwrap_or_default();
        ruby.jukugo_reach = self.jukugo_reach.unwrap_or_default();
        ruby.group = self.group_ruby.unwrap_or_default();
        ruby.group_end_limit = self.group_ruby_ends.unwrap_or_default();
        ruby.line_edge = self.ruby_line_edge.unwrap_or_default();
        r.tatechuyoko = self.tcy.unwrap_or_default();
        r.widow = self.widow.unwrap_or(0);
        r.figure_lines = self
            .figure_lines
            .filter(|&n| n > 0)
            .map(|lines| waritsuke_core::FigureLines { lines, penalty: self.figure_lines_penalty.unwrap_or(3000) });
        r.hyphenate = self.hyphenate.unwrap_or(true);
        r.warichu_gap = self.warichu_gap.flatten();
        r.connect_dashes = self.connect_dashes.unwrap_or(r.connect_dashes);
        r.break_before_unit = self.break_before_unit.unwrap_or(r.break_before_unit);
        r.heading.line_gap = self.heading_gap.unwrap_or_default();
        r.heading.keep_at_even_page_end = self.heading_even_end.unwrap_or(r.heading.keep_at_even_page_end);
        r
    }

    fn read_line(&mut self, start: usize, line: &str) -> Result<(), ParseError> {
        let err = |msg: String| ParseError::new(start, start + line.len(), msg);
        let content = line.split_once('#').map_or(line, |(c, _)| c).trim();
        if content.is_empty() {
            return Ok(());
        }
        let Some((key, value)) = content.split_once('=') else {
            return Err(err(format!("`key = value` の形でない：`{content}`")));
        };
        // フォントの値は引用符の後ろにも書けるので、引用符を外す前の値で読む。
        let (key, raw) = (key.trim(), value.trim());
        let value = unquote(raw);
        let uint = || value.parse::<u32>().map_err(|_| err(format!("`{key}` は正の整数：`{value}`")));
        let abs = |v: &str| parse_abs(v).map_err(&err);
        let dup = || err(format!("`{key}` が二度指定された"));
        for (k, kind) in ["footnote", "endnote", "sidenote", "headnote"].into_iter().enumerate() {
            if let Some(name) = key.strip_prefix(kind)
                && let Some(result) = self.notes[k].read(name, key, value)
            {
                return result.map_err(&err);
            }
        }
        match key {
            "lang" => {
                let v = choose(key, value, &[("ja", Lang::Ja), ("en", Lang::En)]).map_err(&err)?;
                put(&mut self.lang, v, dup)
            }
            "direction" => {
                let v = choose(key, value, &[("tate", Direction::Tate), ("yoko", Direction::Yoko)]).map_err(&err)?;
                put(&mut self.direction, v, dup)
            }
            "mode" => {
                put(&mut self.paged, choose(key, value, &[("paged", true), ("unpaged", false)]).map_err(&err)?, dup)
            }
            "fontsize" => {
                let v = abs(value)?;
                if v <= Sp::ZERO {
                    return Err(err(format!("`fontsize` は正の長さ：`{value}`")));
                }
                put(&mut self.font_size, v, dup)
            }
            "jafontscale" => {
                let v = parse_scaled(value).map_err(&err)?;
                if v.0 <= 0 {
                    return Err(err(format!("`jafontscale` は正の数：`{value}`")));
                }
                put(&mut self.ja_font_scale, v, dup)
            }
            "jafontsize" => Err(err("`jafontsize` は参照のみ（`fontsize` × `jafontscale`）で、指定できない".into())),
            "paper" => {
                let mut it = value.split_whitespace();
                let (Some(w), Some("x"), Some(h), None) = (it.next(), it.next(), it.next(), it.next()) else {
                    return Err(err(format!("`paper` は `<幅> x <高さ>` の形：`{value}`")));
                };
                put(&mut self.paper, PaperSize { width: abs(w)?, height: abs(h)? }, dup)
            }
            "lines" => put(&mut self.lines, uint()?, dup),
            "chars" => put(&mut self.chars, uint()?, dup),
            "head" => put(&mut self.head, abs(value)?, dup),
            "gutter" => put(&mut self.gutter, abs(value)?, dup),
            "binding" => put(
                &mut self.binding,
                choose(key, value, &[("right", Binding::Right), ("left", Binding::Left)]).map_err(&err)?,
                dup,
            ),
            "columns" => match uint()? {
                0 => Err(err("`columns` は 1 以上".into())),
                n => put(&mut self.columns, n, dup),
            },
            "columngap" => put(&mut self.column_gap, parse_length(value).map_err(&err)?, dup),
            "linenumbers" => put(&mut self.line_numbers, line_numbers(value).map_err(&err)?, dup),
            "columnbalance" => put(
                &mut self.column_balance,
                choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?,
                dup,
            ),
            "firstpage" => match uint()? {
                0 => Err(err("`firstpage` は 1 以上".into())),
                n => put(&mut self.first_page, n, dup),
            },
            "foliostart" => put(&mut self.folio_start, uint()?, dup),
            "folio" => put(&mut self.folio_style, choose(key, value, &FOLIO_STYLES).map_err(&err)?, dup),
            "folioorder" => put(&mut self.folio_order, choose(key, value, &FOLIO_ORDERS).map_err(&err)?, dup),
            "foliopos" | "revfoliopos" => {
                const NAMES: [(&str, FolioPosition); 8] = [
                    ("foreedge-top", FolioPosition::ForeEdgeTop),
                    ("foreedge-bottom", FolioPosition::ForeEdgeBottom),
                    ("center-top", FolioPosition::CenterTop),
                    ("center-bottom", FolioPosition::CenterBottom),
                    ("gutter-top", FolioPosition::GutterTop),
                    ("gutter-bottom", FolioPosition::GutterBottom),
                    ("foreedge-side-top", FolioPosition::ForeEdgeSideTop),
                    ("foreedge-side-bottom", FolioPosition::ForeEdgeSideBottom),
                ];
                let list = value
                    .split(',')
                    .map(|v| choose(key, v.trim(), &NAMES))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(&err)?;
                let slot = if key == "foliopos" { &mut self.folio_positions } else { &mut self.rev_folio_positions };
                put(slot, list, dup)
            }
            "revfoliostart" => put(&mut self.rev_folio_start, uint()?, dup),
            "foliosize" => match parse_scaled(value).map_err(&err)? {
                k if k.0 <= 0 => Err(err(format!("`foliosize` は正の数：`{value}`"))),
                k => put(&mut self.folio_size, k, dup),
            },
            "foliodistance" => put(&mut self.folio_distance, parse_length(value).map_err(&err)?, dup),
            "folioindent" => put(&mut self.folio_indent, parse_length(value).map_err(&err)?, dup),
            "baselineskip" => put(&mut self.pitch, parse_length(value).map_err(&err)?, dup),
            "leading" => put(&mut self.leading, parse_length(value).map_err(&err)?, dup),
            "kinsoku" => {
                let level = match value {
                    "1" => KinsokuLevel::Level1,
                    "2" => KinsokuLevel::Level2,
                    "3" => KinsokuLevel::Level3,
                    "4" => KinsokuLevel::Level4,
                    _ => return Err(err(format!("`kinsoku` は 1〜4：`{value}`"))),
                };
                put(&mut self.kinsoku, level, dup)
            }
            "indent" => put(&mut self.indent, parse_length(value).map_err(&err)?, dup),
            "adjust" => put(
                &mut self.adjust,
                choose(
                    key,
                    value,
                    &[
                        ("pushin", waritsuke_core::LineAdjust::PushInFirst),
                        ("pushout", waritsuke_core::LineAdjust::PushOutOnly),
                    ],
                )
                .map_err(&err)?,
                dup,
            ),
            "reduction" => {
                let m = match value {
                    "jlreq" => Reduction::Jlreq,
                    "jis" => Reduction::Jis,
                    "books" => Reduction::Books,
                    _ => return Err(err(format!("`reduction` は `jlreq`・`jis`・`books` のどれか：`{value}`"))),
                };
                put(&mut self.reduction, m, dup)
            }
            "parallelarea" => put(
                &mut self.parallel_area,
                choose(key, value, &[("textblock", ParallelArea::TextBlock), ("margin", ParallelArea::Margin)])
                    .map_err(&err)?,
                dup,
            ),
            "sidenoteside" => put(
                &mut self.sidenote_side,
                choose(key, value, &[("foreedge", SidenoteSide::ForeEdge), ("right", SidenoteSide::Right)])
                    .map_err(&err)?,
                dup,
            ),
            "parallelchars" => put(&mut self.parallel_chars, uint()?, dup),
            "parallelgap" => put(&mut self.parallel_gap, parse_length(value).map_err(&err)?, dup),
            "focusbreak" => put(
                &mut self.focus_breaking,
                choose(key, value, &[("greedy", LineBreaking::Greedy), ("optimal", LineBreaking::Optimal)])
                    .map_err(&err)?,
                dup,
            ),
            "hanging" => {
                put(&mut self.hanging, choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?, dup)
            }
            "restoreiteration" => put(
                &mut self.restore_iteration,
                choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?,
                dup,
            ),
            "rubyposition" => put(
                &mut self.ruby_position,
                choose(key, value, &[("naka", RubyPosition::Naka), ("kata", RubyPosition::Kata)]).map_err(&err)?,
                dup,
            ),
            "rubyonkatakana" => put(
                &mut self.ruby_katakana,
                choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?,
                dup,
            ),
            "figurelines" | "figurelinespenalty" => put(
                if key == "figurelines" { &mut self.figure_lines } else { &mut self.figure_lines_penalty },
                value.parse::<u32>().map_err(|_| err(format!("`{key}` は 0 以上の整数：`{value}`")))?,
                dup,
            ),
            "widow" => put(
                &mut self.widow,
                value.parse::<u32>().map_err(|_| err(format!("`widow` は 0 以上の整数：`{value}`")))?,
                dup,
            ),
            "align" => {
                let style =
                    crate::body::paragraph_style(&format!("align={value}"), Default::default()).map_err(&err)?;
                put(&mut self.align, style.align, dup)
            }
            "headinggap" => put(
                &mut self.heading_gap,
                choose(key, value, &[("half", HeadingLineGap::Half), ("third", HeadingLineGap::Third)])
                    .map_err(&err)?,
                dup,
            ),
            "headingevenpageend" => put(
                &mut self.heading_even_end,
                choose(key, value, &[("keep", true), ("next", false)]).map_err(&err)?,
                dup,
            ),
            "unitbreak" => put(
                &mut self.break_before_unit,
                choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?,
                dup,
            ),
            "dashjoin" => put(
                &mut self.connect_dashes,
                choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?,
                dup,
            ),
            "hyphenate" => {
                put(&mut self.hyphenate, choose(key, value, &[("true", true), ("false", false)]).map_err(&err)?, dup)
            }
            "tatechuyoko" => put(
                &mut self.tcy,
                choose(key, value, &[("compress", TcyFit::Compress), ("overflow", TcyFit::Overflow)]).map_err(&err)?,
                dup,
            ),
            "jukugo" => put(
                &mut self.jukugo,
                choose(key, value, &[("jis", JukugoMethod::Jis), ("jlreq", JukugoMethod::Jlreq)]).map_err(&err)?,
                dup,
            ),
            "rubyoverhang" => put(
                &mut self.ruby_overhang,
                choose(
                    key,
                    value,
                    &[("jlreq", RubyOverhang::Jlreq), ("half", RubyOverhang::Half), ("none", RubyOverhang::None)],
                )
                .map_err(&err)?,
                dup,
            ),
            "rubyopeningbracket" => put(
                &mut self.ruby_bracket,
                choose(
                    key,
                    value,
                    &[
                        ("full", BracketOverhang::Full),
                        ("half", BracketOverhang::Half),
                        ("none", BracketOverhang::None),
                    ],
                )
                .map_err(&err)?,
                dup,
            ),
            "jukugoreach" => put(
                &mut self.jukugo_reach,
                choose(key, value, &[("1", RubyReach::Full), ("1.5", RubyReach::OneAndHalf)]).map_err(&err)?,
                dup,
            ),
            "groupruby" => put(
                &mut self.group_ruby,
                choose(key, value, &[("121", GroupRubySpacing::Ratio121), ("justify", GroupRubySpacing::Justify)])
                    .map_err(&err)?,
                dup,
            ),
            "grouprubyends" => put(
                &mut self.group_ruby_ends,
                choose(key, value, &[("1", RubyReach::Full), ("1.5", RubyReach::OneAndHalf)]).map_err(&err)?,
                dup,
            ),
            "rubylineedge" => put(
                &mut self.ruby_line_edge,
                choose(key, value, &[("ruby", RubyLineEdge::Ruby), ("base", RubyLineEdge::Base)]).map_err(&err)?,
                dup,
            ),
            "warichugap" => {
                let v = if value == "none" { None } else { Some(parse_length(value).map_err(&err)?) };
                put(&mut self.warichu_gap, v, dup)
            }
            "jafont" => put(&mut self.ja_font, parse_font(raw).map_err(&err)?, dup),
            "mathfont" => put(&mut self.math_font, parse_font(raw).map_err(&err)?, dup),
            "font" => put(&mut self.latin_font, parse_font(raw).map_err(&err)?, dup),
            // 上書きのフォントは一行に一つ。繰り返して書いた順に並べる。
            "override" => {
                self.overrides.push(parse_rule(raw).map_err(&err)?);
                Ok(())
            }
            "fallback" => put(&mut self.fallback, parse_rules(raw).map_err(&err)?, dup),
            // 書体のフォントは一行に一つ。
            "face" => {
                self.faces.push(parse_face(raw).map_err(&err)?);
                Ok(())
            }
            // 色の定義は一行に一つ：`color = 名前 値`（値は色の式か `色空間:値`）。
            "color" => {
                let (name, expr) = value
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| err(format!("`color` は `名前 値`：`{value}`")))?;
                let color = self.colors.parse(expr).map_err(&err)?;
                self.colors.define(name.trim(), color);
                Ok(())
            }
            "pagecolor" => {
                let color = self.colors.parse(value).map_err(&err)?;
                put(&mut self.page_color, color, dup)
            }
            "scriptlang" => put(&mut self.script_lang, value.to_owned(), dup),
            "codefamily" => put(&mut self.code_family, value.to_owned(), dup),
            "facelink" => {
                let link = parse_link(raw).map_err(&err)?;
                if self.links.iter().any(|l| l.family == link.family && l.script == link.script) {
                    return Err(err(format!("`facelink` の `{} {:?}` が二度指定された", link.family, link.script)));
                }
                self.links.push(link);
                Ok(())
            }
            _ => {
                // 見出しの階層ごとの既定：`heading1`〜`heading9`。
                if let Some(level) =
                    key.strip_prefix("heading").and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=9).contains(n))
                {
                    HeadingLevels::new(Direction::Tate).set(level, value).map_err(&err)?;
                    let slot = &mut self.heading_levels[usize::from(level) - 1];
                    return put(slot, value.to_owned(), dup);
                }
                Err(err(format!("知らない設定：`{key}`")))
            }
        }
    }

    /// 既定値を補う。必須の値がなければ `errors` に足し、その値には仮の値を入れる（戻り値は `errors` が空のときだけ使う）。
    fn finish(self, span: SourceSpan, errors: &mut Vec<ParseError>) -> FrontMatter {
        let rules = self.rules();
        let mut report = |message: String| errors.push(ParseError { span, message });
        let chars_per_line = required(self.chars, "chars", &mut report);
        let mut font = |v: Option<FontSpec>, name: &str| {
            v.unwrap_or_else(|| {
                report(format!("`{name}` の指定がない"));
                FontSpec::Path(String::new())
            })
        };
        let (ja_font, latin_font) = (font(self.ja_font, "jafont"), font(self.latin_font, "font"));
        let line_spacing = match (self.pitch, self.leading) {
            (Some(l), None) => LineSpacing::Pitch(l),
            (None, Some(l)) => LineSpacing::Leading(l),
            (None, None) => {
                report("`baselineskip` か `leading` の指定がない".into());
                LineSpacing::Pitch(Length::Abs(Sp::ZERO))
            }
            (Some(l), Some(_)) => {
                report("`baselineskip` と `leading` は一方だけを指定する".into());
                LineSpacing::Pitch(l)
            }
        };
        let direction = self.direction.unwrap_or(Direction::Tate);
        let mode = if self.paged.unwrap_or(true) {
            let default = Pagination::for_direction(direction);
            let first_page = self.first_page.unwrap_or(default.first_page);
            let mut folio = Numbering::default();
            folio.start = self.folio_start.unwrap_or(first_page);
            folio.style = self.folio_style.unwrap_or(default.folio.style);
            folio.order = self.folio_order.unwrap_or_default();
            // 逆ノンブル：書き方は同じで、増え方を逆にする。
            let mut reverse = folio;
            reverse.start = self.rev_folio_start.unwrap_or(0);
            reverse.order = match folio.order {
                FolioOrder::Ascending => FolioOrder::Descending,
                FolioOrder::Descending => FolioOrder::Ascending,
            };
            if self.rev_folio_positions.is_some() != self.rev_folio_start.is_some() {
                report("`revfoliopos` と `revfoliostart` は両方を指定する".into());
            }
            let mark = |position, numbering| {
                let mut m = FolioMark::new(position);
                m.size = self.folio_size.unwrap_or(m.size);
                m.distance = self.folio_distance.or(m.distance);
                m.indent = self.folio_indent.unwrap_or(m.indent);
                m.numbering = numbering;
                m
            };
            let folio_marks = (self.folio_positions.iter().flatten().map(|&p| mark(p, None)))
                .chain(self.rev_folio_positions.iter().flatten().map(|&p| mark(p, Some(reverse))))
                .collect();
            PageMode::Paged {
                paper: required(self.paper, "paper", &mut report),
                lines_per_page: required(self.lines, "lines", &mut report),
                head: required(self.head, "head", &mut report),
                gutter: required(self.gutter, "gutter", &mut report),
                pagination: {
                    let mut p = default;
                    p.binding = self.binding.unwrap_or(p.binding);
                    (p.first_page, p.folio, p.folio_marks) = (first_page, folio, folio_marks);
                    p.line_numbers = self.line_numbers.clone().flatten();
                    p
                },
                columns: Columns {
                    count: self.columns.unwrap_or(1),
                    gap: self.column_gap.unwrap_or(Columns::default().gap),
                    balance: self.column_balance.unwrap_or(true),
                },
            }
        } else {
            let given = [
                (self.paper.is_some(), "paper"),
                (self.lines.is_some(), "lines"),
                (self.head.is_some(), "head"),
                (self.gutter.is_some(), "gutter"),
                (self.binding.is_some(), "binding"),
                (self.first_page.is_some(), "firstpage"),
                (self.folio_start.is_some(), "foliostart"),
                (self.folio_style.is_some(), "folio"),
                (self.folio_order.is_some(), "folioorder"),
                (self.folio_positions.is_some(), "foliopos"),
                (self.folio_size.is_some(), "foliosize"),
                (self.folio_distance.is_some(), "foliodistance"),
                (self.folio_indent.is_some(), "folioindent"),
                (self.rev_folio_positions.is_some(), "revfoliopos"),
                (self.rev_folio_start.is_some(), "revfoliostart"),
                (self.columns.is_some(), "columns"),
                (self.column_gap.is_some(), "columngap"),
                (self.column_balance.is_some(), "columnbalance"),
                (self.line_numbers.is_some(), "linenumbers"),
            ];
            for (_, name) in given.iter().filter(|(set, _)| *set) {
                report(format!("`mode = unpaged` では `{name}` を指定できない"));
            }
            PageMode::Unpaged
        };
        FrontMatter {
            lang: self.lang.unwrap_or(Lang::Ja),
            direction,
            font_size: self.font_size.unwrap_or(Sp::PT.scale(Scaled(10 * 65536))),
            ja_font_scale: self.ja_font_scale.unwrap_or(Scaled::ONE),
            mode,
            chars_per_line,
            line_spacing,
            rules,
            focus_breaking: self.focus_breaking.unwrap_or_default(),
            notes: {
                let mut notes = NoteSettings::for_direction(direction);
                let [f, e, s, h] = self.notes;
                f.apply(&mut notes.footnote);
                e.apply(&mut notes.endnote);
                s.apply(&mut notes.sidenote);
                h.apply(&mut notes.headnote);
                let p = &mut notes.parallel;
                p.area = self.parallel_area.unwrap_or(p.area);
                p.side = self.sidenote_side.unwrap_or(p.side);
                p.chars = self.parallel_chars.unwrap_or(p.chars);
                p.gap = self.parallel_gap.unwrap_or(p.gap);
                notes
            },
            ja_font,
            latin_font,
            math_font: self.math_font,
            overrides: self.overrides,
            fallback: self.fallback.unwrap_or_default(),
            faces: self.faces,
            links: {
                // 既定の従属：`sans` の和文は `gothic`、`gothic` の欧文は `sans`（書かれた組は書かれたとおり）。
                let mut links = self.links;
                for (family, script, to) in [("sans", Script::Ja, "gothic"), ("gothic", Script::Latin, "sans")] {
                    if !links.iter().any(|l| l.family == family && l.script == script) {
                        links.push(FamilyLink { family: family.into(), script, to: to.into() });
                    }
                }
                links
            },
            page_color: self.page_color,
            script_lang: self.script_lang,
            body: BodyDefaults {
                colors: self.colors,
                code_family: self.code_family.unwrap_or_default(),
                align: self.align.unwrap_or_default(),
                headings: {
                    let mut levels = HeadingLevels::new(direction);
                    for (k, arg) in self.heading_levels.iter().enumerate() {
                        if let Some(arg) = arg {
                            levels.set(k as u8 + 1, arg).expect("読んだときに確かめてある");
                        }
                    }
                    levels
                },
            },
        }
    }
}

/// 名前の決まった値の一つを選ぶ。
pub(crate) const FOLIO_STYLES: [(&str, FolioStyle); 3] =
    [("arabic", FolioStyle::Arabic), ("kanji", FolioStyle::Kanji), ("roman", FolioStyle::RomanLower)];
pub(crate) const FOLIO_ORDERS: [(&str, FolioOrder); 2] =
    [("ascending", FolioOrder::Ascending), ("descending", FolioOrder::Descending)];

pub(crate) fn choose<T: Copy>(key: &str, value: &str, pairs: &[(&str, T)]) -> Result<T, String> {
    pairs.iter().find(|(name, _)| *name == value).map(|&(_, v)| v).ok_or_else(|| {
        let names: Vec<_> = pairs.iter().map(|(n, _)| format!("`{n}`")).collect();
        format!("`{key}` は {} のどれか：`{value}`", names.join("・"))
    })
}

/// 一度だけ指定できる値を入れる。
fn put<T>(slot: &mut Option<T>, v: T, dup: impl FnOnce() -> ParseError) -> Result<(), ParseError> {
    if slot.replace(v).is_some() { Err(dup()) } else { Ok(()) }
}

/// 必須の値を取り出す。なければ報告し、仮の値（`Default`）を返す。
fn required<T: Default>(v: Option<T>, name: &str, report: &mut impl FnMut(String)) -> T {
    v.unwrap_or_else(|| {
        report(format!("`{name}` の指定がない"));
        T::default()
    })
}

fn unquote(v: &str) -> &str {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)
}

/// `facelink` の値：`ファミリー 文字の種類 従うファミリー`（`sans ja gothic`）。`rm` は主のファミリー。
fn parse_link(value: &str) -> Result<FamilyLink, String> {
    let words: Vec<&str> = value.split_whitespace().collect();
    let [family, script, to] = words[..] else {
        return Err(format!("`facelink` は `ファミリー 文字の種類 従うファミリー`：`{value}`"));
    };
    let script = match script {
        "ja" => Script::Ja,
        "latin" => Script::Latin,
        _ => return Err(format!("`facelink` の文字の種類は `ja` か `latin`：`{script}`")),
    };
    let name = |n: &str| if n == "rm" { String::new() } else { n.to_owned() };
    Ok(FamilyLink { family: name(family), script, to: name(to) })
}

/// `linenumbers = step=5, restart=page|document, size=0.7, gap=1zw`（`none` で置かない。値を省いたキーは既定）。
fn line_numbers(value: &str) -> Result<Option<waritsuke_core::LineNumbers>, String> {
    if value.trim() == "none" {
        return Ok(None);
    }
    let mut n = waritsuke_core::LineNumbers::default();
    let mut seen = Vec::new();
    for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((k, v)) = item.split_once('=') else {
            return Err(format!("`linenumbers` は `キー=値` を `,` で区切って書く：`{item}`"));
        };
        let (k, v) = (k.trim(), v.trim());
        if seen.contains(&k) {
            return Err(format!("`{k}` が二度指定された"));
        }
        seen.push(k);
        match k {
            "step" => {
                n.step = v.parse().ok().filter(|&s: &u32| s >= 1).ok_or(format!("`step` は 1 以上の整数：`{v}`"))?
            }
            "restart" => {
                n.per_page = match v {
                    "page" => true,
                    "document" => false,
                    _ => return Err(format!("`restart` は `page`・`document` のどちらか：`{v}`")),
                }
            }
            "size" => {
                n.size = parse_scaled(v)?;
                if n.size.0 <= 0 {
                    return Err(format!("`size` は正の数：`{v}`"));
                }
            }
            "gap" => n.gap = parse_length(v)?,
            _ => return Err(format!("`linenumbers` の知らないキー：`{k}`")),
        }
    }
    Ok(Some(n))
}
