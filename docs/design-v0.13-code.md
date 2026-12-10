# v0.13.0 の設計：コードブロック・インラインのコード・中央の浮動体

状態：案（2026-12-11）。決めたことは §8 に移す。表に移したらこのメモは消す。

## 1. 目的

- Markdown のフェンスで囲んだコードブロックとインラインのコードを、コアの型で表せるようにする。
- 構文の色分けは使う側が決め、コアは色と書体の付いた字を組むだけにする。Tree-sitter はコアの外の口でつなぐ。
- 合字は、普通の合字（`fi` など）は切り、演算子の合字（`->`・`!=` など）は使う側が選んだ所だけ使えるようにする。
- コードブロックと浮動体の兼ね合いを決め、プレビュー（`Mode::Preview`）で、本文の中に置く浮動体（中央の浮動体）を
  足す。

## 2. コアの型

```rust
/// コードブロック。元の行ごとに、色と書体の付いたインライン要素を持つ。
pub struct CodeBlock {
    pub lines: Vec<CodeLine>,
    /// 言語の名前（Markdown のフェンスの情報文字列と同じ流儀。`Script { lang }` と同じ）。コアは解釈しない。
    pub lang: Option<String>,
    pub style: CodeStyle,
}

pub struct CodeLine {
    /// 字（`InlineKind::Text`）だけ。色分けの単位ごとに分ける（字の色・太さ・OpenType の機能は `InlineStyle`）。
    pub inlines: Vec<Inline>,
}

pub struct CodeStyle {
    /// 字の大きさ・書体（等幅の欧文と、和文）。行送りは字の大きさの倍率。
    pub size: Scaled,
    pub leading: Scaled,
    pub family: String,
    /// タブの幅（欧文の一字の送りの何倍か）。
    pub tab: u32,
    pub wrap: CodeWrap,
    /// 行番号（最初の番号。`None` は付けない）。
    pub line_numbers: Option<u32>,
    /// ブロックの背景と、背景の内側の空き。
    pub background: Option<Fill>,
    pub padding: Length,
    /// この行数以下のブロックはページ・段で分けない。分けるときの、前後に残す最小の行数。
    pub keep_lines: u32,
    pub orphans: u32,
}

pub enum CodeWrap {
    /// 折り返さない（行長を超えた字は版面の外に出し、診断で知らせる）。
    None,
    /// 行長で折り返す。続きの行は `indent` だけ下げる。
    Char { indent: Length },
}
```

- `Block::Code(CodeBlock)` を足す（`Block` は `non_exhaustive`）。
- 行は和文の組版の規則で組まない：字間の調整（ベタ・四分アキ）、行頭・行末の禁則、ぶら下げ、そろえ（両端）、
  空白の詰めをしない。空白・タブはそのまま幅を取る。字の送りはフォントのまま。
- 折り返しの位置は、空白の後ろを先に探し、なければ字（書記素）の境。
- 行番号はコアが置く（折り返すと元の行と表示の行がずれるので、置く位置は組んだ結果で決まる）。元の行の最初の表示の
  行に、ブロックの始まりの側の欄に右そろえで置く。
- 行送りはブロックの中だけの値で、ブロック全体は本文の行送りの整数倍に切り上げる（別行の引用と同じ）。
- ページ・段の境は表示の行の間。`keep_lines` 以下は分けない。
- 背景は表示リストの罫（`DisplayItem::Rule`）として、字より前（下）に置く。ページ・段で分かれたら断片ごとに塗る。
  この「ブロックの背景」は、後で GitHub のアラートや注意書きのブロックにも使う。

## 3. 合字と OpenType の機能

- `InlineStyle::features: Vec<FontFeature>`（`FontFeature { tag: [u8; 4], value: u32 }`）を足す。整形のとき、その
  インライン要素の字に当てる。整形はインライン要素ごとなので、合字は要素の境をまたがない。
- コードブロックの既定は `liga`・`clig`・`dlig`・`calt` を切る。演算子の合字を使うなら、入力の層が演算子の字を別の
  インライン要素にして、その要素だけ `calt`（フォントによっては `liga`）を入れる。Tree-sitter の `operator` の捕捉が
  その単位になる。
- 段落の結果のキャッシュの鍵に `features` を入れる。

## 4. 和文の字の幅

- コードの中の和文の字は、和文のフォントの送りのまま置く（欧文の 2 字分とは限らない）。
- 列をそろえたいときのために、和文の字を欧文の一字の送りの 2 倍に合わせる指定（`CodeStyle::ja_columns: bool`。字形を
  横に縮める・中央に置く）を足すかは §8 の 1。

## 5. Tree-sitter との口

コアは Tree-sitter を知らない。新しいクレート `waritsuke-highlight` に置く。

```rust
/// 色分けの一つ：元の文字列のバイトの範囲と、捕捉の名前（`keyword`・`operator`・`string.special` など）。
pub struct Highlight { pub range: Range<usize>, pub name: String }

pub trait Highlighter {
    fn highlight(&self, lang: &str, source: &str) -> Vec<Highlight>;
}

/// 捕捉の名前から字の様式へ。名前は点で区切った長いものから順に引く（`keyword.function` → `keyword`）。
pub struct Theme { /* 名前 → InlineStyle の差分（色・太さ・字形・features） */ }

/// 元の文字列を行に分け、色分けで要素に分けてコードブロックにする。
pub fn code_block(source: &str, lang: Option<&str>, h: Option<&dyn Highlighter>, theme: &Theme, style: CodeStyle) -> CodeBlock;
```

- feature `tree-sitter` で、`tree-sitter-highlight` を使う `Highlighter` を作る。文法は同梱しない（使う側が
  `register(lang, HighlightConfiguration)` で渡す）。依存を重くしないためと、文法の版を使う側が選べるようにするため。
- texlike の `\begin{code}[lang=rust]` と、後の Markdown の層は、この関数でコードブロックを作る。色分けは使う側が
  渡したときだけ。

## 6. インラインのコード

- 新しい要素は作らず、`InlineStyle` で表す：等幅の書体、背景のベタ塗り（`background`。v0.12.0 で入れた）、
  `features`、空白を詰めない指定（`verbatim: bool`）。
- 前後の和文との間は、欧文と同じに四分アキ。中で改行してよいかは §8 の 5。

## 7. 浮動体との兼ね合い

### 7.1 天地の浮動体・全面・見開き

- コードブロックの行は本文の行と同じに段に積むので、天地の浮動体が段の長さを減らすのは本文と同じ。
- 分けないブロック（`keep_lines` 以下）が今の段に入らなければ、次の段から置く（分割禁止のまとまりと同じ）。

### 7.2 回り込む浮動体

- コードの行は短い行長で組み直さない（折り返しの位置が変わり、読みにくい）。回り込む浮動体の横の行には置かず、
  浮動体の後ろの行から置く（空いた行は空けたまま）。

### 7.3 中央の浮動体（新しく足す）

- `FloatArea::Here`：参照の位置の段に入るなら、その位置（ブロックの間）にそのまま置き、本文を回り込ませない。入らな
  ければ次の段の天に送る（そこから先は `TopOrBottom` と同じ）。後ろの本文は先に流す。
- プレビュー（貪欲法のページ分割）だけで扱う。一度で決まるので振動しない。`Mode::Compile` では `TopOrBottom` として
  扱い、診断で知らせる（状態に「どこまで入るか」が加わり、動的計画法の状態が増えすぎるため）。
- 分けないコードブロックと中央の浮動体が続くとき：どちらも入らなければ、原稿の順に次の段へ送る（コードブロックを
  先に置き、浮動体は送る）。組み直し（`Relayout`）で文言が変わってページが動いても、各回の組み方は一度で決まる。

## 8. 決めたこと（2026-12-11）

1. コードの中の和文の字の幅は三通りから選ぶ：`JaWidth::Font`（フォントの幅のまま。既定）、`Double`（欧文の 2 字分）、
   `FiveThirds`（欧文の 5/3 字分。3:5）。欧文の 1 字分はラテンのフォントの空白の送り。
2. 折り返しの既定は折り返す（`CodeStyle::wrap = true`）。続きの行の字下げは、その行の行頭の字下げ（空白）の幅。
3. 行番号はコアで置く（`CodeStyle::line_numbers`）。
4. 中央の浮動体は `FloatArea::Here`（§7.3 のとおり。入らなければ次の段の天）。置き待ちの浮動体があれば追い越さない。
5. インラインのコードは `\code{…}` で、等幅のファミリーと合字を切る機能を当てるだけ（中で改行してよい。空白の扱いは
   本文と同じ）。空白を詰めない指定は、要るとわかってから入れる。
6. 色分けは任意のハイライタとの口なので、クレート名は `waritsuke-highlight`。Tree-sitter は feature `tree-sitter`
   の `TreeSitter`（注入した言語も、登録した名前で色分けする）。
7. 演算子の合字は、テーマの `operator` の様式の `features` に `calt` などを入れて使う。整形は要素ごとなので、合字は
   演算子の範囲の中だけでできる。
