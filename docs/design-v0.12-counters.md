# v0.12.0 設計：カウンタ・番号の参照・キャプション

実装を任せるための設計書。型・界面・関数の形と、それぞれが守る性質を決める。処理の中身は書かない。
既存のコードの書き方（日本語のドキュメントコメント、`Sp`、`Length`、診断の返し方）に合わせること。

## 0. 前提と方針

- 番号は文書の中の順（書いた順）だけで決まる。組む前に文書を一度なめて値を決め、組み直しはしない
  （ページ参照 `PageRef` のように組んだ後に決めるものとは別の処理）。
- 浮動体も書いた順に数える（置いた順では数えない）。
- 見出しにも浮動体にも、番号専用のフィールドは足さない。番号は段落の中のインライン要素
  （`Step`・`Counter`・`CounterRef`）で書く。仕組みを一つにするため。
- カウンタの種類（系列）は名前で決まり、使う側が自由に増やせる。宣言しない名前は、親のない
  カウンタとして初めて使ったときにできる。
- 親を持つカウンタ（従属カウンタ）は、親が進むと 0 に戻る。
- 互換を壊してよい（0.12.0）。

## 1. 型（`waritsuke-core`、`doc.rs`）

```rust
/// カウンタの宣言。宣言しない名前のカウンタは、親のないカウンタとして使える。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CounterDef {
    pub name: String,
    /// 親のカウンタの名前。親が進むと、このカウンタは 0 に戻る。
    pub parent: Option<String>,
}

impl CounterDef {
    pub fn new(name: impl Into<String>, parent: Option<String>) -> CounterDef;
}
```

`Document` にフィールドを足す：

```rust
pub struct Document {
    pub settings: Settings,
    pub blocks: Vec<Block>,
    /// カウンタの宣言（順は問わない）。
    pub counters: Vec<CounterDef>,
}
```

`InlineKind` に三つの変種を足す（`InlineKind` は `#[non_exhaustive]` なので、変種の追加は互換を壊さない。
`Document` のフィールドの追加は壊す）：

```rust
/// カウンタを一つ進める。組版では何も置かない。`label` があれば、進めた後の全カウンタの値をその名前で
/// 記録し、[`InlineKind::CounterRef`] の参照先にする。
Step { counter: String, label: Option<String> },

/// カウンタの今の値（この位置までに進めた値。一度も進めていなければ 0）を、書式 `format`
/// （[`crate::format_number`] の書式）で組む。
Counter(CounterText),

/// 名前 `label` の [`InlineKind::Step`] の位置での、カウンタ `counter` の値を、書式 `format` で組む。
/// 参照先がなければ「??」（診断を返す）。
CounterRef(CounterRefText),
```

```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CounterText {
    pub counter: String,
    pub format: String,
    /// 組む文字列。組版のエンジンが決めて入れる（入力では `None`、そのときは `??` で組む）。
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CounterRefText {
    pub label: String,
    pub counter: String,
    pub format: String,
    /// [`CounterText::text`] と同じ。
    pub text: Option<String>,
}
```

キャプション（`BlockObject` にフィールドを足す）：

```rust
pub struct BlockObject {
    // 既存のフィールド …
    /// キャプション。`None` は付けない。
    pub caption: Option<Caption>,
}

/// ブロックの外部オブジェクトのキャプション。オブジェクトと一緒に置き（浮動体なら一緒に動く）、行取りに
/// 含める。段落は本文と同じに組み、行長はオブジェクトの行の方向の長さ（[`BlockObject::length`]、`None` は
/// 行長）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Caption {
    pub paragraph: Paragraph,
    pub side: CaptionSide,
    /// オブジェクトとキャプションの間の空き（行送り方向）。長さの `zw` は本文の和文の字の大きさ。
    pub gap: Length,
}

impl Caption {
    /// `side` は `After`、`gap` は 0。
    pub fn new(paragraph: Paragraph) -> Caption;
}

/// キャプションを置く側（行送り方向。横組の `Before` は上、縦組の `Before` は右）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CaptionSide {
    Before,
    #[default]
    After,
}
```

`lib.rs` で `CounterDef`・`CounterText`・`CounterRefText`・`Caption`・`CaptionSide` を公開する。

## 2. 値を決める処理（`waritsuke-core`、新しいファイル `counters.rs`）

```rust
//! カウンタ（`InlineKind::Step`・`Counter`・`CounterRef`）の値を、組む前に文書の順で決める。

/// 文書の `Counter`・`CounterRef` の `text` を決めて入れる。前と違うものがあれば `true`。
/// 診断（宣言の誤り、参照先のない `CounterRef`、同じ `label` の `Step` が二つ）は `diagnostics` に足す。
pub(crate) fn resolve_counters(doc: &mut Document, diagnostics: &mut Vec<Diagnostic>) -> bool;

/// 文書にカウンタの要素（`Step`・`Counter`・`CounterRef`）があるか。なければ `resolve_counters` を呼ばない
/// （文書を複製しないため）。
pub(crate) fn has_counters(doc: &Document) -> bool;
```

守る性質：

1. 走査の順は `engine::visit_inlines` と同じ（ブロックの順、段落の中の順、注の本文は合印の位置）。
   キャプションの段落も走査に含める（オブジェクトを書いた位置、`side` によらずオブジェクトの直後）。
   `visit_inlines` と `has_unresolved_refs` にもキャプションを足すこと。
2. 二回なめる：一回目で `Step` を数えて `label` ごとの値を記録し、二回目で `Counter`・`CounterRef` に
   文字列を入れる（`CounterRef` は後ろの `Step` も参照できる）。
3. `Step { counter: c }` は `c` を 1 進め、`c` を祖先に持つカウンタ（子・孫…）をすべて 0 に戻す。
4. 宣言の誤りは診断を返し、その宣言を無視する：同じ名前の宣言が二つ（後ろを無視）、親が宣言にも
   `Step` にも出ない名前（親なしとして扱う）、親の連鎖が輪になる（輪の中の宣言の親を外す）。
5. `Counter` の値は、この位置までの値（進めていなければ 0）。書式は `format_number(format, value)` で、
   前・番号・後ろをつないだもの。番号の字がない書式はそのまま。
6. 参照先のない `CounterRef` は `"??"` と診断。同じ `label` の `Step` が二つあれば、最初のものを使い診断。
7. 決定的であること（同じ文書から同じ結果）。`HashMap` の順に依存しない。

## 3. エンジンへのつなぎ（`engine.rs`）

`Engine::layout_with` の初めで、`has_counters(doc)` なら文書を複製して `resolve_counters` を呼び、
以降はその文書で組む（ページ参照の組み直しの前）。値は組み方によらないので、組み直しのたびに呼ばない。

- 段落の組版のキャッシュは段落の中身（`text` を含む）を鍵にしているので、番号が変わった段落だけが組み
  直される。これを試験で確かめること（§6 の 5）。
- `para.rs` の `build` で、`Counter`・`CounterRef` は `text`（`None` なら `"??"`）を `b.text` で組み、
  `Step` は何も置かない（アンカーと同じ扱い。`b.anchors` には足さない）。
- `decor.rs` の文字列の取り出し（柱の見出しなど）でも、`Counter`・`CounterRef` は `text` を使う。

## 4. キャプションの組版

- エンジンが段落の列（`paragraphs`）を作るところで、キャプションの段落を新しい種類 `Kind::Caption` として
  足す（字の大きさは本文と同じ。行長はオブジェクトの `length`、`None` は行長）。段落の番号（`focus`）には
  数えない。
- オブジェクトの `Piece` の `extent` は、オブジェクトの行取り ＋ `gap` ＋ キャプションの行数分の行送りを、
  行取りに切り上げたもの。浮動体でも同じ（一つの `Piece` のまま、一緒に動く）。
- 描くところ（`Row::Object` を表示リストにする処理）で、キャプションの行を `side` の側に、オブジェクトと
  同じ揃え（`align`）の位置に置く。
- 回り込む浮動体（`wrap`）にキャプションを付けた場合も、回り込む範囲にキャプションを含める。
- 扉の中の `TitleItem::Object` も同じ。

## 5. テスト用の記法（`waritsuke-texlike`）

| 記法 | 意味 |
|---|---|
| `\newcounter{fig}` ・ `\newcounter{fig}[chapter]` | `CounterDef`。どこに書いてもよい（文書全体に効く）。組版では何も置かない |
| `\step{fig}` ・ `\step[label=fig:a]{fig}` | `Step` |
| `\counter{fig}` ・ `\counter[format=図1]{fig}` | `Counter`（`format` の既定は `1`） |
| `\counterref{fig:a}{fig}` ・ `\counterref[format=第1章]{fig:a}{chapter}` | `CounterRef` |
| `\blockobject[…, caption="…", captionside=before, captiongap=0.5zw]{パス}` | キャプション。`caption` の値は段落の原稿として読む（中に `\step`・`\counter` を書ける）。`captionside` は `before`・`after`（既定）|

`docs/texlike.md` の表に足す。誤り（知らないキー、`format` の空）は既存の命令と同じに `ParseError` を返す。

## 6. 試験（守る性質ごとに一つ以上）

`crates/waritsuke-core/src/tests.rs`（フォントの要らないものは `counters.rs` の中の単体の試験にする）：

1. 親のないカウンタ：`Step` 三回の後の `Counter` が 3。進める前の `Counter` は 0。
2. 従属カウンタ：`chapter` → `section`。chapter を進めると section が 0 に戻る。孫も戻る。
3. `CounterRef` が後ろの `Step` を参照できる。参照先がなければ `??` と診断。
4. 宣言の誤り：重複、輪、知らない親で、診断を返して組める（panic しない）。
5. キャッシュ：見出しを一つ足すと、後ろの番号の段落の `text` が変わり、組んだ結果の字が変わる。
6. キャプション：オブジェクトの行取りにキャプションの行が足される。`Before`・`After` で置く側が変わる。
   浮動体（天地）でキャプションが一緒に動く。
7. 書式：`format_number` の各字（`1`・`a`・`一`…）が `Counter` で使える。

フォントのない環境では組版の試験が黙って飛ぶので、`counters.rs` の単体の試験はフォントに依存させないこと。
`waritsuke-texlike/tests/parse.rs`：各命令の読み取りと誤り。

## 7. 文書と変更履歴

- `CHANGELOG.md` の「未公開」：追加（カウンタ・参照・キャプション）、変更（互換を壊す：`Document::counters`、
  `BlockObject::caption`）。
- `LIMITATIONS.md` §5 の「見出しの番号・文字列の参照と浮動体の番号はまだない」「キャプションはない」を消す。
- `docs/texlike.md` に §5 の記法。

## 8. 範囲外

- 置いた順で浮動体を数えること。
- 番号の字の幅を固定すること（番号は本文の字として組む。値は組む前に決まるので不要）。
- 「図 2.3」の組み合わせを一つの要素にすること（`Counter` を並べて書く。マクロ・フロントの仕事）。
- 構造の節（special。v0.12.x）、数式（別のクレート）。
