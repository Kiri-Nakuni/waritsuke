//! JLReq の文字クラスと、附属書の表（空き量・分割の可否・詰める処理・空ける処理）。
//!
//! 表のデータは `data/jlreq/*.tsv`（附属書の PDF から抽出したもの）を正とし、ここではそれを読んで引く関数を
//! 持つ。セルの「注 n）」は、注記の本文（docs/jlreq-rules.md）に従ってこのファイルで解釈する。
//! 量の単位は、字の大きさの 1/8（eighths）。

use std::sync::LazyLock;

/// 文字クラス（cl-01〜cl-30）。値はクラスの番号。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Class(u8);

// 名前の一覧として、まだ使わないクラスの定数も持つ。
#[allow(dead_code)]
impl Class {
    pub const OPENING: Class = Class(1);
    pub const CLOSING: Class = Class(2);
    pub const HYPHEN: Class = Class(3);
    pub const DIVIDING: Class = Class(4);
    pub const MIDDLE_DOT: Class = Class(5);
    pub const FULL_STOP: Class = Class(6);
    pub const COMMA: Class = Class(7);
    pub const INSEPARABLE: Class = Class(8);
    pub const ITERATION: Class = Class(9);
    pub const PROLONGED: Class = Class(10);
    pub const SMALL_KANA: Class = Class(11);
    pub const IDEOGRAPHIC_SPACE: Class = Class(14);
    pub const HIRAGANA: Class = Class(15);
    pub const KATAKANA: Class = Class(16);
    pub const MATH_SYMBOL: Class = Class(17);
    pub const MATH_OPERATOR: Class = Class(18);
    pub const IDEOGRAPHIC: Class = Class(19);
    pub const RUBY_BASE: Class = Class(22);
    pub const JUKUGO_RUBY_BASE: Class = Class(23);
    pub const GROUPED_NUMERAL: Class = Class(24);
    pub const WESTERN_SPACE: Class = Class(26);
    pub const WESTERN: Class = Class(27);
    pub const TATECHUYOKO: Class = Class(30);

    /// 附属書 B〜E の表の行・列として使うクラス。cl-17・cl-18 は表にないので cl-19 として引く
    /// （JLReq §3.7.4 は全角で扱うとする。v0.1.0 の簡略化）。
    fn table_index(self) -> usize {
        match self.0 {
            17 | 18 => 19,
            n => n as usize,
        }
    }

    /// 半角の字形として扱い、字の外側に空きを足すクラス（JLReq §2.5.3）。全角の字形の中の墨の位置
    /// （字送りの方向の、全角の枠の始まりからの距離。単位は 1/8 字）を返す。
    pub fn half_width_ink_offset(self) -> Option<u8> {
        match self.0 {
            1 => Some(4),         // 始め括弧：墨は後ろ半分
            2 | 6 | 7 => Some(0), // 終わり括弧・句点・読点：墨は前半分
            5 => Some(2),         // 中点類：墨は中央
            _ => None,
        }
    }

    /// 欧文の字のクラス（欧文のフォントで組み、縦組では 90° 回転する）。
    pub fn is_western(self) -> bool {
        matches!(self.0, 24..=27)
    }
}

/// 禁則の段階（JLReq 附属書 C.3）。既定は 3（JLReq の既定）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum KinsokuLevel {
    /// 新聞など。
    Level1,
    /// 雑誌など。
    Level2,
    /// 一般の書籍（JLReq の既定）。々・ー・小書きの仮名の前後での分割を許す。
    #[default]
    Level3,
    /// 一般の書籍（表2 のとおり）。
    Level4,
}

/// 字のクラスを決める（docs/jlreq-rules.md R-1.6 の手順のうち、字だけで決まる部分）。
///
/// 文脈で決まるクラス（ルビの親文字、連数字）は呼び出し側が決める。禁則の段階で扱いの変わる字
/// （々・ー・小書きの仮名）は、ここでは元のクラスを返し、[`relax`] で読み替える。
pub(crate) fn classify(c: char) -> Class {
    let u = c as u32;
    if c == ' ' {
        return Class::WESTERN_SPACE;
    }
    if c.is_ascii_digit() {
        return Class::GROUPED_NUMERAL;
    }
    if (0x21..=0x7E).contains(&u) || (0xA0..=0x24F).contains(&u) {
        return Class::WESTERN;
    }
    // 全角の互換文字は、対応する ASCII の字が cl-01〜cl-19 に挙がっていればそのクラス。
    let key = match u {
        0xFF01..=0xFF5E => u - 0xFEE0,
        0xFFE0 => 0xA2,
        0xFFE1 => 0xA3,
        0xFFE5 => 0xA5,
        _ => u,
    };
    TABLES.class_of.get(&key).copied().unwrap_or(Class::IDEOGRAPHIC)
}

/// 禁則の段階による読み替え（附属書 C.2）。段階 3 以下では 々 を cl-19、ー を cl-16、小書きの仮名を
/// cl-15・cl-16 として扱う。段階 1・2 の追加の許容（cl-03 など）は v0.1.0 では扱わない。
pub(crate) fn relax(c: char, class: Class, level: KinsokuLevel) -> Class {
    if level == KinsokuLevel::Level4 {
        return class;
    }
    match class {
        Class::ITERATION if c == '々' => Class::IDEOGRAPHIC,
        Class::PROLONGED => Class::KATAKANA,
        Class::SMALL_KANA if ('\u{3041}'..='\u{309F}').contains(&c) => Class::HIRAGANA,
        Class::SMALL_KANA => Class::KATAKANA,
        c => c,
    }
}

/// 字の前後の位置。行頭・行末と、字のクラス。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    /// 行頭（行の始まりの前）。
    Head,
    /// 行末（行の終わりの後ろ）。
    End,
    Char(Class),
}

impl Side {
    fn index(self) -> usize {
        match self {
            Side::Head | Side::End => 0,
            Side::Char(c) => c.table_index(),
        }
    }
}

/// 空きの基準（前の字の大きさか、後ろの字の大きさか）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Basis {
    Before,
    After,
}

/// 二つの字の間の空きの一つの成分と、行の調整での扱い。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Space {
    /// 原則の空き（1/8 字）。
    pub amount: u8,
    pub basis: Basis,
    /// 詰める処理：（最小の空き、段階、段階的でなく 0 か元の量かのどちらか）。`None` は詰めない。
    pub shrink: Option<Shrink>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Shrink {
    pub min: u8,
    /// 優先順位の段階（2〜6。第 1 段階は欧文間隔で、表の外で扱う）。
    pub stage: u8,
    /// `1/2=0` のように、中間の量を取らないもの。
    pub discrete: bool,
}

/// 空ける処理（附属書 E 表6）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stretch {
    /// 空けてよい最大の空き（1/8 字）。`None` は限度なし（段階 4）。
    pub max: Option<u8>,
    pub stage: u8,
}

/// `a` の後ろに `b` を置くときの空き（表1）と詰める処理（表3）。`None` はその並びが起きない（×）。
///
/// `a` が `Side::Head` なら `b` を行頭に置くときの前の空き、`b` が `Side::End` なら `a` を行末に置くときの
/// 後ろの空き。
pub(crate) fn spacing(a: Side, b: Side) -> Option<Vec<Space>> {
    let t = &*TABLES;
    let (i, j) = (a.index(), b.index());
    let cell = t.spacing[i][j].as_str();
    let red = t.reduce[i][j].as_str();
    let stage = t.reduce_stage[i][j];
    if cell == "×" {
        return None;
    }
    let note = note_number(cell);
    let one = |amount, basis| Space { amount, basis, shrink: parse_shrink(red, stage) };
    let spaces = match note {
        None => match parse_space(cell) {
            Some((amount, basis)) => vec![one(amount, basis)],
            None => vec![],
        },
        // 注2・注6：行末の終わり括弧・句点・読点の後ろは二分（JLReq の原則）。
        Some(2 | 6) => vec![one(4, Basis::Before)],
        // 注4：行末の中点類の後ろは四分。表3 の注5 で、段階 3 でベタにしてよい。
        Some(4) => {
            vec![Space { amount: 2, basis: Basis::Before, shrink: Some(Shrink { min: 0, stage: 3, discrete: true }) }]
        }
        // 注3：中点類と中点類の間は、前の四分＋後ろの四分。表3 の注1 で、どちらも段階 4 でベタまで。
        Some(3) => {
            let s = Some(Shrink { min: 0, stage: 4, discrete: false });
            vec![
                Space { amount: 2, basis: Basis::Before, shrink: s },
                Space { amount: 2, basis: Basis::After, shrink: s },
            ]
        }
        // 注5：句点類・読点類の後ろに中点類。前の二分＋後ろの四分。表3 の注2・注3：中点の四分は段階 4 で
        // ベタまで、読点の二分は段階 5 でベタまで、句点の二分は詰めない。
        Some(5) => {
            let first = (a == Side::Char(Class::COMMA)).then_some(Shrink { min: 0, stage: 5, discrete: false });
            vec![
                Space { amount: 4, basis: Basis::Before, shrink: first },
                Space { amount: 2, basis: Basis::After, shrink: Some(Shrink { min: 0, stage: 4, discrete: false }) },
            ]
        }
        // 注12：単位記号中の文字の後ろの中点類は、後ろの四分。
        Some(12) => {
            vec![Space { amount: 2, basis: Basis::After, shrink: Some(Shrink { min: 0, stage: 4, discrete: false }) }]
        }
        // 注13：行頭・行末の欧文間隔は 0。
        // 注14〜16：々・ー・小書きの仮名を行頭に置くこと（禁則の段階で読み替えてから引くので、ここに来るのは
        // 段階 4 で行頭に置くとき。分割の可否の側で禁止する）。
        // 注17：行頭の始め括弧の前はベタ。
        // 注1・7・8・9・10・11：ルビの掛けやルビの親文字の間の扱い。空きはベタ（掛けはルビの側で扱う）。
        Some(_) => vec![],
    };
    Some(spaces)
}

/// `a` と `b` の間（行の途中）を空ける処理（表6）。`None` は空けない。
///
/// `same_group` は、二つの字が同じ親文字群（ルビ）・同じ種類の分離禁止文字の並び などのとき。
pub(crate) fn stretch(a: Class, b: Class, same_group: bool) -> Option<Stretch> {
    let t = &*TABLES;
    let (i, j) = (a.table_index(), b.table_index());
    let cell = t.expand[i][j].as_str();
    let stage = t.expand_stage[i][j];
    if note_number(cell).is_some() {
        // 注4・5・6(10)・7・12：別の群なら段階 3 で四分まで、同じ群なら空けない。
        // 注8・9・10(cl-27→cl-13)・11：空けない、または段階 3（量記号・数字の後ろは空けない）。
        // v0.1.0 では、群が別なら段階 3 で四分まで、それ以外は空けない。
        return (!same_group && stage != 0).then_some(Stretch { max: Some(2), stage: 3 });
    }
    match (cell, stage) {
        (_, 0) => None,
        ("1/4-1/2", s) => Some(Stretch { max: Some(4), stage: s }),
        ("1/4", s) => Some(Stretch { max: Some(2), stage: s }),
        ("", s) => Some(Stretch { max: None, stage: s }),
        (other, _) => panic!("表6 の知らない値：{other}"),
    }
}

/// `a` と `b` の間で改行してよいか（表2）。禁則の段階による読み替えは、クラスを決めるときに済ませておく。
pub(crate) fn can_break(a: Class, b: Class) -> bool {
    let cell = TABLES.linebreak[a.table_index()][b.table_index()].as_str();
    // 注5（同じ種類の分離禁止文字）・注6〜8（同じ親文字群）・注13（同じ縦中横）は、群の判定とともに
    // 呼び出し側が扱う。ここでは別の群として分割可にする。
    // 注9（連数字と後置省略記号）・注11（欧文と後置省略記号）・注12（欧文と欧文）は分割不可。
    // 注4（区切り約物と和字間隔）・注10（連数字と欧文）は分割可。
    match cell {
        "" => true,
        "not" | "×" => false,
        c => !matches!(note_number(c), Some(9 | 11 | 12)),
    }
}

fn note_number(cell: &str) -> Option<u8> {
    let rest = cell.strip_prefix("注 ")?;
    rest.trim_end_matches('）').parse().ok()
}

/// `1/2 be` などを（量、基準）にする。`hang` の印は無視する（ルビの側で扱う）。
fn parse_space(cell: &str) -> Option<(u8, Basis)> {
    let mut it = cell.split_whitespace();
    let amount = match it.next()? {
        "1/2" => 4,
        "1/4" => 2,
        "ruby" => return None,
        other => panic!("表1 の知らない値：{other}"),
    };
    let basis = match it.next() {
        Some("be") => Basis::Before,
        Some("af") => Basis::After,
        other => panic!("表1 の知らない基準：{other:?}"),
    };
    Some((amount, basis))
}

fn parse_shrink(cell: &str, stage: u8) -> Option<Shrink> {
    let (min, discrete) = match cell {
        "1/2-0" | "1/4-0" => (0, false),
        "1/2=0" => (0, true),
        "1/4-1/8" => (1, false),
        "1/2-1/4" => (2, false),
        _ => return None,
    };
    (stage != 0).then_some(Shrink { min, stage, discrete })
}

/// 表のデータ。添字はクラスの番号（0 は行頭・行末）。
struct Tables {
    class_of: std::collections::HashMap<u32, Class>,
    spacing: Grid<String>,
    linebreak: Grid<String>,
    reduce: Grid<String>,
    reduce_stage: Grid<u8>,
    expand: Grid<String>,
    expand_stage: Grid<u8>,
}

type Grid<T> = Vec<Vec<T>>;

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mut class_of = std::collections::HashMap::new();
    for line in data_lines(include_str!("../data/jlreq/classes.tsv")) {
        let mut f = line.split('\t');
        let class = parse_class(f.next().expect("クラス"));
        let code: Vec<u32> =
            f.next().expect("符号位置").split(' ').map(|h| u32::from_str_radix(h, 16).expect("16 進")).collect();
        // 一字のものだけを引く（結合文字の列は、先頭の字のクラスに従う）。cl-01〜cl-19 だけを字から引く
        // （cl-20 以降は文脈で決まるか、ASCII の字形違い）。ASCII の符号位置は全角の互換文字を表す
        // （`classify` が全角の互換文字を ASCII に読み替えて引く）。最初に現れたクラスを使う。
        if code.len() == 1 && class.0 <= 19 {
            class_of.entry(code[0]).or_insert(class);
        }
    }
    let (spacing, _) = grid(include_str!("../data/jlreq/spacing.tsv"));
    let (linebreak, _) = grid(include_str!("../data/jlreq/linebreak.tsv"));
    let (reduce, reduce_stage) = grid(include_str!("../data/jlreq/reduce-jlreq.tsv"));
    let (expand, expand_stage) = grid(include_str!("../data/jlreq/expand.tsv"));
    Tables { class_of, spacing, linebreak, reduce, reduce_stage, expand, expand_stage }
});

fn data_lines(src: &str) -> impl Iterator<Item = &str> {
    src.lines().filter(|l| !l.starts_with('#') && !l.is_empty())
}

fn parse_class(s: &str) -> Class {
    match s {
        "head" | "end" => Class(0),
        s => Class(s.strip_prefix("cl-").and_then(|n| n.parse().ok()).expect("cl-NN")),
    }
}

fn grid(src: &str) -> (Grid<String>, Grid<u8>) {
    let mut values = vec![vec![String::new(); 31]; 31];
    let mut stages = vec![vec![0u8; 31]; 31];
    for line in data_lines(src) {
        let mut f = line.split('\t');
        let (a, b) = (parse_class(f.next().expect("行")), parse_class(f.next().expect("列")));
        values[a.0 as usize][b.0 as usize] = f.next().unwrap_or("").to_owned();
        stages[a.0 as usize][b.0 as usize] = f.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    }
    (values, stages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        assert_eq!(classify('「'), Class::OPENING);
        assert_eq!(classify('（'), Class::OPENING); // 全角の互換文字
        assert_eq!(classify('」'), Class::CLOSING);
        assert_eq!(classify('、'), Class::COMMA);
        assert_eq!(classify('。'), Class::FULL_STOP);
        assert_eq!(classify('・'), Class::MIDDLE_DOT);
        assert_eq!(classify('！'), Class::DIVIDING);
        assert_eq!(classify('…'), Class::INSEPARABLE);
        assert_eq!(classify('あ'), Class::HIRAGANA);
        assert_eq!(classify('ア'), Class::KATAKANA);
        assert_eq!(classify('ー'), Class::PROLONGED);
        assert_eq!(classify('っ'), Class::SMALL_KANA);
        assert_eq!(classify('漢'), Class::IDEOGRAPHIC);
        assert_eq!(classify('Ａ'), Class::IDEOGRAPHIC); // 全角の英字は cl-19
        assert_eq!(classify('＝'), Class::MATH_SYMBOL);
        assert_eq!(classify('A'), Class::WESTERN);
        assert_eq!(classify('1'), Class::GROUPED_NUMERAL);
        assert_eq!(classify(' '), Class::WESTERN_SPACE);
        assert_eq!(classify('\u{3000}'), Class::IDEOGRAPHIC_SPACE);
        assert_eq!(classify('한'), Class::IDEOGRAPHIC);
    }

    #[test]
    fn relaxing() {
        assert_eq!(relax('々', Class::ITERATION, KinsokuLevel::Level3), Class::IDEOGRAPHIC);
        assert_eq!(relax('ゝ', Class::ITERATION, KinsokuLevel::Level3), Class::ITERATION);
        assert_eq!(relax('ー', Class::PROLONGED, KinsokuLevel::Level3), Class::KATAKANA);
        assert_eq!(relax('っ', Class::SMALL_KANA, KinsokuLevel::Level3), Class::HIRAGANA);
        assert_eq!(relax('ッ', Class::SMALL_KANA, KinsokuLevel::Level3), Class::KATAKANA);
        assert_eq!(relax('っ', Class::SMALL_KANA, KinsokuLevel::Level4), Class::SMALL_KANA);
    }

    /// 表1・表3 の抜き取り（PDF の画像と照合したもの）。
    #[test]
    fn spacing_samples() {
        let c = Side::Char;
        // 読点の後ろの平仮名：前の字の二分、段階 5 でベタまで。
        assert_eq!(
            spacing(c(Class::COMMA), c(Class::HIRAGANA)),
            Some(vec![Space {
                amount: 4,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 0, stage: 5, discrete: false })
            }])
        );
        // 平仮名の後ろの始め括弧：後ろの字の二分。
        assert_eq!(spacing(c(Class::HIRAGANA), c(Class::OPENING)).unwrap()[0].amount, 4);
        // 行末の句点：二分、段階 2 で 0 か二分か。
        assert_eq!(
            spacing(c(Class::FULL_STOP), Side::End),
            Some(vec![Space {
                amount: 4,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 0, stage: 2, discrete: true })
            }])
        );
        // 行頭の始め括弧の前はベタ。
        assert_eq!(spacing(Side::Head, c(Class::OPENING)), Some(vec![]));
        // 行頭の読点は禁則。
        assert_eq!(spacing(Side::Head, c(Class::COMMA)), None);
        // 平仮名と欧文：後ろの四分、段階 6 で八分まで。
        assert_eq!(
            spacing(c(Class::HIRAGANA), c(Class::WESTERN)),
            Some(vec![Space {
                amount: 2,
                basis: Basis::Before,
                shrink: Some(Shrink { min: 1, stage: 6, discrete: false })
            }])
        );
        // 漢字と漢字はベタ。
        assert_eq!(spacing(c(Class::IDEOGRAPHIC), c(Class::IDEOGRAPHIC)), Some(vec![]));
    }

    #[test]
    fn break_and_stretch_samples() {
        assert!(can_break(Class::HIRAGANA, Class::IDEOGRAPHIC));
        assert!(!can_break(Class::HIRAGANA, Class::COMMA)); // 読点の前
        assert!(!can_break(Class::OPENING, Class::HIRAGANA)); // 始め括弧の後ろ
        assert!(!can_break(Class::WESTERN, Class::WESTERN)); // 欧文の語の中
        assert_eq!(stretch(Class::HIRAGANA, Class::IDEOGRAPHIC, false), Some(Stretch { max: Some(2), stage: 3 }));
        assert_eq!(stretch(Class::CLOSING, Class::OPENING, false), Some(Stretch { max: None, stage: 4 }));
        assert_eq!(stretch(Class::HIRAGANA, Class::WESTERN, false), Some(Stretch { max: Some(4), stage: 2 }));
    }
}
