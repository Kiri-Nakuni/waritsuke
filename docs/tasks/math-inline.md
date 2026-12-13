# 作業の指示：行中の数式をコアにつなぐ

`waritsuke-math` の組んだ数式を、段落の行の中に置き、SVG・Qt・XDV で描けるようにする。設計の理由は
[design-math.md](../design-math.md) にある。この指示書と食い違えば、**この指示書に従う**。

## 0. 進め方

- `dev` の最新から `feat/math-inline` を作って作業する。push・PR・タグ・版の番号の変更はしない。
- §3 の段階ごとに一つコミットする。各コミットで §5 の検査が通ること。
- 指示にない機能、ほかの箇所の整理、依存の追加・更新はしない。指示どおりにできない所があれば、別の方法で
  済ませずに作業を止め、どの項目がなぜできないかを報告する。
- 型・関数の名前はこの指示書のとおりにする。行番号は書いていないので、識別子で探す。
- コミットの作者の名前は `Nakuni Kiri`（`git -c user.name="Nakuni Kiri" commit`）。git の設定は変えない。
  メッセージは日本語で、直前の履歴の書き方に合わせる。
- コメントと文書は日本語。既存のコメントの密度に合わせ、公開の型と関数には `///` を付ける。

## 1. 範囲

する：行中の式の入力の型、組み手のトレイト、表示リスト、三つのフロントの描画、テスト用の記法、試験、文書。

しない：

- 別行の式、式番号、証明の終わりの印
- TeX の数式から MathML への変換（入力は MathML だけ）
- 式の中の改行、式の中の和文（`MissingGlyph` の診断だけ）
- 式の選択とコピー（Qt の `select.rs` は変えない）、PDF の構造の木

## 2. 守ること

- `waritsuke-core` は `waritsuke-math`・`formulary`・`skrifa` に依存しない。`waritsuke-texlike`・`waritsuke-xdv` も
  `waritsuke-math` に依存しない。
- formulary の型を `waritsuke-math` の公開の API に出さない。
- 式のない文書の組版の結果（`Page::fingerprint`、SVG、XDV）は変わらない。
- `InlineKind::Object` の扱いは変えない。式を `InlineObject` に変換して済ませない。

## 3. 段階

### 段階 1：コアの型と口

新しいファイル `crates/waritsuke-core/src/formula.rs` を作り、`lib.rs` から次を公開する。

```rust
/// 数式。中身はコアが解釈しない。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Formula {
    /// 組み手に渡す式（`waritsuke-math` では MathML）。
    pub source: String,
    /// 代替テキスト。組み手がないとき・組めないときは、これを字として組む。
    pub alt: String,
    /// 別行の式と同じ大きさで組むか（和の上下の添え字など）。
    pub display: bool,
}

pub trait Formulas {
    fn layout(&self, source: &str, cx: &FormulaContext<'_>) -> Result<FormulaLayout, String>;
    fn revision(&self) -> u64 { 0 }
}

#[non_exhaustive]
pub struct FormulaContext<'a> { pub size: Sp, pub display: bool, pub font: &'a FontData }

pub struct FormulaLayout {
    pub width: Sp, pub ascent: Sp, pub descent: Sp,
    pub items: Vec<FormulaItem>,
    pub problems: Vec<FormulaProblem>,
}

pub enum FormulaItem {
    Glyph { id: u16, x: Sp, y: Sp, size: Sp, fill: Option<Fill> },
    Rule { rect: Rect, fill: Option<Fill> },
}

#[non_exhaustive]
pub enum FormulaProblem {
    MissingGlyph(char),
    UnknownElement(String),
    InvalidStructure { element: String, detail: String },
    Mirrored,
}
```

- `FormulaContext` には公開の `new(size, display, font)` を付ける（外のクレートの試験で作れるように）。
- `FormulaLayout` の座標：原点は左端の基準線の上、x は右、y は下に増える。`ascent`・`descent` はどちらも正。`items` は
  描く順。`fill` の `None` は、その式のインライン要素の字の色。
- `FormulaLayout`・`FormulaItem`・`FormulaProblem` は段落のキャッシュに入るので、`cache` feature で
  `Serialize`・`Deserialize` を derive する。そのために足りない derive（`Fill`・`Rect` など）は足してよい。ほかの
  実装は変えない。
- `InlineKind::Formula(Formula)` を足す。
- `FontSet::math: Option<FontData>` を足す。`FontSet::new` は `None`。`FontSet { … }` と書いている
  `waritsuke-texlike/src/lib.rs` は `None` を入れる（段階 4 で設定につなぐ）。
- `Engine::load_faces` の `all` に `set.math` を足す（`Layout::fonts` に入る）。
- `context_key` に、`set.math` の `id()` と、組み手の有無・`revision()` を足す。**組み手のない、`math` が `None` の
  ときも、段落の鍵が変わってよい**（鍵は保存のキャッシュの中だけで使い、ヘッダーの版で捨てられる）。
- `Engine::set_formulas(&mut self, f: impl Formulas + Send + Sync + 'static)` を、`set_generate` と同じ形で足す。
- `Message` に次を足し、日本語の文を書く。

| 変種 | 返すとき |
|---|---|
| `FormulaUnavailable` | 組み手がない、または `FontSet::math` が `None` |
| `FormulaFailed { why: String }` | `Formulas::layout` が `Err` |
| `FormulaProblem(FormulaProblem)` | `FormulaLayout::problems` の一つずつ |

  `Cx::set_lines` の診断の種類の対応で、`FormulaProblem(MissingGlyph(_))` は `DiagnosticKind::MissingGlyph` にする。
  ほかは `Input`。

### 段階 2：段落の中の箱

`para.rs` の `Ctx` に `formulas: Option<&'a dyn Formulas>` と `math: Option<&'a FontData>` を足す。`Ctx { … }` を作って
いる所はすべて埋める。本文の段落（`engine.rs` の `cache_paras`）には実物を渡し、飾りの字（`decor.rs`）と窓見出し
（`engine/heading.rs`）は、その場から `Engine` の値に届くなら渡し、届かなければ `None` でよい（報告に書く）。

`build` の `match &inline.kind` に `InlineKind::Formula(f)` を足す。`Builder::formula(&mut self, f, idx)` を作り、次を行う。

1. 組み手と `math` のどちらかがなければ、`problems` に `FormulaUnavailable` を積み、`self.text(&f.alt, idx)` で組んで
   終える。
2. `Formulas::layout` を、`size = self.cx.latin_size`、`display = f.display` で呼ぶ。`self.cx` は、インライン要素の書式を
   反映した後の値。
3. `Err` なら `FormulaFailed` を積み、1 と同じに `alt` を組む。
4. 幅が `layout.width`（負なら 0）、字形のない箱を一つ置く。`Unit` の作り方は `InlineKind::Object` の枝と同じ。
   クラスは両側とも `Class::WESTERN`、大きさは `self.cx.latin_size`。
5. `problems` を一つずつ `Message::FormulaProblem` として積む。
6. 行の中心線から基準線までの距離 `b` を求める。倒した欧文・横組の欧文と同じ値にする（`Placement::Horizontal` と
   `Placement::Rotated` の計算と同じ式）。
   - 横組：`ja_baseline(cx.ja_size)`
   - 縦組：欧文の主のフォントの `to_sp(ascender() + descender(), latin_size).half()`
7. `Para` に足す欄 `formulas: Vec<FormulaBox>` に、`FormulaBox { inline: idx, baseline: b, layout }` を積む。
8. `extents` に `(idx, layout.ascent - b, layout.descent + b)` を積む。行送りは広げない。

`InlineStyle` の `size` は `latin_size` に効く。`raise` は最初の版では効かなくてよい。

`HeadingMark::text_of`（`decor.rs`）に枝を足し、`alt` を使う。

### 段階 3：表示リストとフロント

`display.rs` に足す。

```rust
#[non_exhaustive]
pub struct PlacedFormula {
    pub rect: Rect,
    pub source: String,
    pub alt: String,
    /// `Glyphs` と `Rule` だけ。ページの座標。
    pub items: Vec<DisplayItem>,
    pub special: Option<u32>,
}
```

- `DisplayItem::Formula(PlacedFormula)` を足す。`derive` はほかの要素に合わせる。
- `Page::fingerprint` に、式の `rect`・`source`・`alt`・`special` と中の要素を入れる。今の、要素ごとのハッシュを関数に
  出して再帰で呼ぶ。**式のないページの値は変えない。**
- `Page::primitives(&self) -> impl Iterator<Item = &DisplayItem>`：`all_items` の順で、`Formula` だけをその `items` に開く。

`engine/emit.rs` の、インラインの外部オブジェクトを置くループ（`para.units[set.start..=set.last]` を回す所）の隣で、箱の
`u.inline` が `para.formulas` にあれば式を置く。`at = origin + set.positions[n]` とする。

| | 式の中の点 (x, y) のページの位置 | 式の中の矩形 (x, y, w, h) のページの矩形 |
|---|---|---|
| 横組 | (at + x, center + b + y) | (at + x, center + b + y, w, h) |
| 縦組 | (center − b − y, at + x) | (center − b − y − h, at + x, h, w) |

- 字形は `GlyphRun`：`font` は `FontSet::math` の `id()`、`rotation` は横組 `Upright`・縦組 `Clockwise90`、倍率は 1、`role` は
  新しい変種 `RunRole::Formula`、`text` は空、`cluster` は 0、`source` はそのインライン要素のもの。続く字形で大きさと
  塗りが同じものは、一つの並びにまとめる。描く順は変えない。
- `fill` が `None` の字形・矩形には、インライン要素の `InlineStyle::fill` を使う（`Emit::paints` の塗り）。輪郭の線は
  付けない。
- `rect` は、式の中の矩形 `(0, −ascent, width, ascent + descent)` を上の表で移したもの。
- `special` は、式と中の要素のどちらにも、外部オブジェクトと同じ `self.specials.and_then(|s| s.of(p, inline))` を入れる。

フロントは、`page.all_items()` を `page.primitives()` に替える：`waritsuke-svg/src/lib.rs`、`waritsuke-xdv/src/lib.rs`、
`waritsuke-qt/src/paint.rs`（4 か所）。空の `text` の並びで XDV の書き出しが誤りにならないことを確かめる。文字列なしの
字形の並びの命令が要るなら、`/home/suima/lib/xdv/SPEC.md` の opcode の説明に従う。

### 段階 4：組み手と記法

`waritsuke-math`：

- `MathLayout`・`MathItem`・`MathGlyph`・`Warning` を消し、`MathFont::layout` は
  `layout(&self, mathml: &str, size: Sp, display: bool) -> Result<FormulaLayout, Error>` にする。`display` は、読んだ
  `MathRoot::display` を上書きして伝える（MathML の `display` 属性より優先。`displaystyle` 属性は残す）。
- `mirrored` の字形が一つでもあれば `FormulaProblem::Mirrored` を一つ返し、反転せずに置く。
- `pub struct MathMl;` を作り、`Formulas` を実装する。`MathFont` は呼ばれるたびに作る（キャッシュしない）。
- 今の試験は、型の名前だけを替えて残す。

`waritsuke-texlike`：

- フロントマターの `mathfont`。値の書き方と読み込みは `font` と同じ。省けば `None`。
- `\formula[alt="…", display=false]{MathML}`。引数は `balanced_arg` で範囲を取り、原稿の字をそのまま `source` にする
  （中の命令・空白・改行を解釈しない）。`alt` を省けば空。知らないキー・重なったキーは誤り。引用・注・見出し・表の
  こまの中でも書ける。

`Engine` を作っている `waritsuke-render`（`waritsuke-svg`）と、Qt の層の `preview.rs`・`examples/snapshot.rs` で
`engine.set_formulas(waritsuke_math::MathMl)` を呼ぶ。この二つのクレートに `waritsuke-math` への依存を足す。
`crates/waritsuke-svg/tests/fixtures.rs` の `fixtures_lay_out_cleanly` でも呼ぶ（呼ばないと段階 5 の見本で診断が出て落ちる）。

### 段階 5：見本と文書

- `tests/fixtures/` に `math-yoko.tex` と `math-tate.tex` を足す。既存の見本と同じ書き方で、分数、根号、添え字、
  `display=true` の和、`mathcolor` の付いた式、見出しの中の式、注の中の式を入れる。フォントの指定は既存の見本に合わせ、
  `mathfont` は `/usr/local/texlive/2026/texmf-dist/fonts/opentype/public/stix2-otf/STIXTwoMath-Regular.otf` にする。
  見本は診断なしで組めること（`fixtures_lay_out_cleanly` が確かめる）。背の高い式が隣の行に掛かる診断が出るなら、
  見本の行送りを広げる。診断の条件は変えない。`tests/fixtures/README.md` の表にも足す。
- `docs/texlike.md`（`mathfont` と `\formula`）、`CHANGELOG.md` の `## 未公開`、`LIMITATIONS.md`（数式の組版の項を直し、
  §1 の「しない」を今の制限として書く）、`README.md` のクレートの表、`docs/design-math.md` の状態を直す。
- `FontSet` の欄と `MathFont::layout` の変更は互換を壊すので、CHANGELOG の `### 変更` に書く。

## 4. 試験

コアの試験は formulary を使わず、決まった値を返す組み手を試験の中に作る（例：幅 20pt、`ascent` 8pt、`descent` 3pt、
(0, 0) に字形 1、(2pt, −3pt) に幅 10pt・高さ 1pt の矩形）。`FontSet::math` には試験の欧文のフォントを入れてよい。

コア（`crates/waritsuke-core/src/tests.rs`）：

1. 横組：式の字形の y が、同じ行の欧文の字の y と等しい。矩形の位置が §3 の表のとおり。
2. 縦組：式の字形の x が、同じ行の倒した欧文の字の x と等しい。矩形の幅と高さが入れ替わり、位置が表のとおり。
3. 「漢」＋式＋「字」の式の前後の空きが、同じ段落で式を欧文 1 語に替えたときの空きと等しい。
4. 見出しの中の式は、組み手に渡る `size` が見出しの欧文の大きさになる（組み手が受けた値を記録する）。
5. 組み手がない・`math` が `None`・`Err` の三つで、`alt` の字が組まれ、決めた診断が一つ出る。
6. 同じ文書を二度組むと、二度目は組み手が呼ばれない。式の文字列を変えると呼ばれる。
7. `primitives` に `Formula` が残らず、順が `all_items` と同じ。塗りは、式の指定があればそれ、なければインライン要素の色。
8. `cache` feature：式のある文書のキャッシュを保存して読み、組み手を呼ばずに同じ結果になる。

`waritsuke-math`：`MathMl` を `Formulas` として使い、`display` で和の添え字の位置（`ascent`）が変わること。
`waritsuke-texlike`：記法の読み取りと誤り。
`waritsuke-xdv`：式のある文書を書き、誤りにならず、数式のフォントが入ること。

試験はフォントがないと黙って飛ばす。足した試験ごとに、始めに一時的に `panic!` を入れて、走っていることを確かめてから
消す。

## 5. 検査

どれも誤り・警告なしで通ること。

```bash
cargo fmt --all --check
QMAKE=/usr/bin/qmake6 cargo clippy --workspace --all-targets -- -D warnings
QMAKE=/usr/bin/qmake6 cargo test --workspace
cargo test -p waritsuke-core --features serde,cache
cargo +1.88 build -p waritsuke-core -p waritsuke-texlike -p waritsuke-svg -p waritsuke-math --all-targets
cargo tree -p waritsuke-core -e normal | grep -E "formulary|skrifa"    # 何も出ないこと
```

見本を描いて目で確かめる。SVG と PDF の両方で、分数の線・根号・添え字が崩れず、縦組では式が倒した欧文と同じ線に並ぶこと。

```bash
cargo run -p waritsuke-svg --bin waritsuke-render -- --pdf tests/fixtures/math-yoko.tex /tmp/math-yoko
```

## 6. 報告

- 段階ごとのコミットと、§5 の各検査の結果（失敗があればその出力）。
- 指示のとおりにしなかった所と、その理由。なければ「なし」。
- `Ctx` に組み手を渡せず `None` にした所。
- 見本を描いて気づいた崩れ。
