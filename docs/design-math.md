# 数式の設計（`waritsuke-math`）

行中の式のつなぎの作業の指示は [tasks/math-inline.md](tasks/math-inline.md)。

状態：行中の MathML は実装済み（2026-12-14）。テスト用の記法（`mathfont`・`\formula`）からコアを通して
SVG・Qt・XDV に描ける。LaTeX の数式の一部は `mode=tex` で入力できる。別行の式と式番号（§4）は未実装。

Wiki の Design §12 の検討を置き換える。違いは §6 にまとめる。

## 1. 契約

1. コア → 数式：式の鍵、字の大きさ、別行か行中か、数式のフォント。
2. 数式 → コア：数式レイアウト（幅・基準線の上下の大きさと、字形・矩形の並び）。
3. コア → 描画フロント：数式レイアウトを、置いた位置・向き・色を決めて表示リストに載せる。フロントがそれを描く。

補うのは次の三つ。

- **コアは `waritsuke-math` に依存しない。** 契約の型とトレイトはコアに置き、`waritsuke-math` が実装する。描画は
  コアの型だけを見る。`waritsuke-render` と Qt は組み手に `waritsuke_math::MathMl` を指定する。
- **コアから呼ぶ。** 見出し・注・表の中の字の大きさはコアが決めるので、入力の層が先に組んでおくことはできない。
- **数式レイアウトに構造を入れない。** 中身は字形と矩形だけにする。分数や添え字の木を渡すと、SVG・Qt・XDV・PDF の
  どれもが数式の組版を知ることになる。構造が要るのは PDF/UA-2 の MathML だけで、それは鍵で引く（§3.4）。

## 2. 今の `waritsuke-math`

```rust
MathFont::new(&FontData) -> Result<MathFont<'_>, Error>       // MATH テーブルがなければ誤り
MathFont::layout(&self, mathml: &str, size: Sp, display: bool) -> Result<FormulaLayout, Error>

pub struct FormulaLayout {
    pub width: Sp, pub ascent: Sp, pub descent: Sp,
    pub items: Vec<FormulaItem>,    // Glyph（番号・位置・大きさ・塗り）か Rule（矩形・塗り）
    pub problems: Vec<FormulaProblem>,
}
```

- 入力は MathML。組版は formulary 0.3（MathML Core、MIT OR Apache-2.0）で、その型は公開の API に出さない。
- formulary は長さを CSS の px とみなして `pt` を解くので、1in = 72.27pt = 96px で換算して渡す。
- formulary は、フォントにない字を警告なしで落とす（幅も取らない）。`\text{それ以外}` のような和文がこれに当たる。
  `waritsuke-math` が cmap を調べ、`FormulaProblem::MissingGlyph` で知らせる。

## 3. コアとのつなぎ

### 3.1 入力

```rust
InlineKind::Formula(Formula)
Block::Formula(BlockFormula)        // 別行（§4、未実装）

pub struct Formula {
    pub source: String,             // 式そのもの（MathML）。組み手が解釈し、コアは比べるだけ
    pub alt: String,                // 代替テキスト
    pub display: bool,              // 行中のまま別行の式の大きさで組むか
    pub lines: Option<u32>,         // 本文と引用の行取り
}
```

`Formula` は外部オブジェクト（`InlineObject`）に混ぜない。外部オブジェクトは大きさを入力の層が決めるが、数式は
コアの渡す字の大きさから決まる。

### 3.2 組み手

```rust
pub trait Formulas {
    fn layout(&self, source: &str, cx: &FormulaContext<'_>) -> Result<FormulaLayout, String>;
    /// 組み手の設定が変わったら変える値。段落のキャッシュの鍵に入れる。
    fn revision(&self) -> u64 { 0 }
}

pub struct FormulaContext<'a> {
    pub size: Sp,
    pub display: bool,
    pub font: &'a FontData,
}

Engine::set_formulas(impl Formulas + Send + Sync + 'static)
```

- `FormulaLayout` はコアの型。字形のフォントは渡した `font` と決まっているので、持たない。
- 呼ぶのは段落の中間表現を作るとき。式の文字列は段落の鍵に入っているので、変わらない段落の式は組み直さない。
- 組み手がないとき・誤りのときは、`alt` を普通の字として組み、診断を返す。
- 数式のフォントは `FontSet::math: Option<FontData>`。`Layout::fonts` にも入れ、フロントがほかのフォントと同じに引く。
  `FontSet` は公開の欄を並べた構造体なので、欄を足すと互換が壊れる。

### 3.3 置き方

- 行中：幅 `width` の、中で改行しない箱。基準線を、その行の欧文の字と同じ線に合わせる。前後の空きは欧文（cl-27）と
  同じにする（和文との間は四分アキ）。
- 縦組：箱ごと時計回りに 90° 倒し、倒した欧文と同じ線に合わせる。
- 既定では行送りを広げない。本文・引用では `lines` 行の中央に式と本文を置ける。隣の行の字の枠に掛かれば、大きさを変えた字と同じ診断（`Para::extents`）を返す。
- 行中の式の改行：最初の版ではしない。入れるときは `FormulaLayout` を区切りの並びにし、区切りの間に罰を持たせる。
  区切る位置は数式の側が最上位の関係・演算子の後ろから選び、コアは任意の改行位置と同じに扱う。

### 3.4 表示リスト

```rust
DisplayItem::Formula(PlacedFormula {
    rect: Rect, source: String, alt: String, special: Option<u32>, separator: Option<char>,
    items: Vec<DisplayItem>,        // Glyphs と Rule だけ。ページの座標で、色は色の表の番号
})
Page::primitives()                  // all_items の式を、中の字形と矩形に開いたもの
```

- 座標を倒す計算と色の表への登録は、コアが表示リストを作るときに済ませる。色の表は文書に一つで、フロントからは
  足せないため。
- 式をまとまりとして扱わないフロントは、`all_items` の代わりに `primitives` を使うだけで描ける。
- Qt は式を本文の読む順に選び、`alt`（空なら `source`）をコピーする。式の前の空白や改行は `separator` に持つ。
- 左右を反転した字形は `GlyphRun` で表せない（倍率は正）。右から左へ書く数式だけで使うので、診断を返して反転せずに描く。

## 4. 別行の式と番号

```rust
pub struct BlockFormula {
    pub formula: Formula,
    /// 番号。`\step{equation}（\counter{equation}）` に当たる段落。参照は今のカウンタのラベルで引く。
    pub number: Option<Paragraph>,
    pub number_side: NumberSide,    // 行頭か行末。既定は行末
    pub align: Align,               // 既定は中央
    pub lines: BlockLines,
}
```

- 番号はコアが置く。数式の側に `\tag` を組ませると、カウンタと参照に乗らない。
- 式は行長の中央に置き、番号と重なるなら番号の反対側へ寄せる。それでも入らなければ番号を次の行に送る。
- 一行ごとに番号を付ける揃えた式（`align`）は、行ごとの基準線を数式の側から返す必要がある。最初の版では全体に一つ。
- 証明の終わりの印を別行の式の行に置く扱いは、これが入ってから決める。

## 5. 依存

- formulary の既定の feature は切る。`shaping` は harfrust 0.13 を使い、コアの 0.16 と二つ抱える。切ると、`sin` のような
  複数の字の並びにカーニングが入らない。
- `skrifa` 0.46 を直接使うのは cmap のためだけ。formulary と同じ版にそろえる（`read-fonts` はコアの 0.47 と二つになる）。
- TeX の数式を MathML に直すのは入力の層。式 12 本で試した（2026-12-14）。

| クレート | 結果 | 最低の Rust |
|---|---|---|
| pulldown-latex 0.8（MIT） | 10 本を変換できた。`\tag` は読まない（番号はコアが置くので困らない） | 1.74 |
| math-core 0.9（MIT） | `\lim` の出力に HTML の実体参照 `&ApplyFunction;` が入り、XML として読めない | 1.96 |
| tex2math 2.5 | LGPL なので試していない | — |

  残る 1 本は両方とも誤りを返すべき未定義の命令で、どちらも誤りを返した。**pulldown-latex を採用した。** math-core は、
  ワークスペースの最低の Rust（1.88）より新しいものが要る。

## 6. Design §12 からの変更

- 数式を外部オブジェクトの鍵で渡す形をやめ、コアから組み手を呼ぶ。字の大きさが文脈で決まるため。
- コアが字形・罫に下ろして表示リストに混ぜる形をやめ、式を一つの要素として載せる。フロントは式のまとまりを保った
  まま扱え、まとまりの要らないフロントは `Page::primitives` で字形と矩形だけを受け取る。

## 7. 決めてほしいこと

1. 和文を含む式（`\text{それ以外}`、`cases` の条件）。formulary は式一つにフォント一つしか使えない。案は、(a) formulary に
   代わりのフォントの口を足す提案を出す、(b) `waritsuke-math` が `mtext` だけを幅の分かる空き（`mspace`）に置き換えて
   組み、後からコアのフォントの字を重ねる。日本語の論文には要るので、(b) で始めることを勧める。
2. 行中の式の前後の空き（§3.3）：四分アキ（和欧間と同じ）にする。【決定：2026-12-14】
