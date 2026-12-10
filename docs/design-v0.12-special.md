# 構造の節（special）の設計（v0.12.0）

## 1. 目的

インラインの範囲やブロックの並びを包み、役割（リンク、式、強調の地色など）を付けて、組んだ結果の位置を返す。
TeX の `\special` と同じく、コアは中身を解釈しない。解釈は表示の層が受け持つ。

使い道：
- リンク（Qt はクリックできる領域、PDF はリンクの注釈）。内部リンクは `Anchor` の名前を指す。
- 式（PDF/UA-2 の構造の木で Formula にし、Alt・MathML を付ける）。
- 地色（`<mark>`）：表示の層が範囲の矩形を字の下に塗る。
- 索引語、校正の印、エディタでの原稿の範囲との対応。

## 2. 決めごと

- コアが持つのは、役割と鍵だけ。中身（URL、Alt、MathML、属性）は文書に入れず、使う側が鍵で引く表に置く
  （文書の `Hash`・`Eq` とプレビューのキャッシュを重くしないため。Design §12 と同じ）。
- 組版の結果は変えない。節を付けても外しても、字の位置・行分割・ページ分割は同じ。
- 節は入れ子にできる（リンクの中の式など）。交差はできない（診断を返し、内側を外す）。

## 3. 入力の型

```rust
/// 構造の節の役割。
#[non_exhaustive]
pub enum SpecialRole {
    Link,
    Formula,
    Mark,
    /// スクリプト（鍵がスクリプトを指す。SVG の `<script>`、PDF の JavaScript など）。
    /// `lang` は言語の名前（Markdown のコードブロックの情報文字列と同じ流儀の名前。例：`javascript`、
    /// `cpp`）。コアは解釈せず比べもしない。`None` なら文書の既定
    /// （`Document::script_lang`）に従う。
    Script { lang: Option<String> },
    /// 使う側が決める役割（名前）。
    Custom(String),
}

pub struct Special {
    pub role: SpecialRole,
    /// 中身を引く鍵。コアは比べるだけ。
    pub key: String,
}

/// 段落の中の節：インラインの番号の範囲（`inlines[start..end]`）。
pub struct InlineSpan { pub range: std::ops::Range<usize>, pub special: Special }

/// ブロックの並びの節：ブロックの番号の範囲。
pub struct BlockSpan { pub range: std::ops::Range<usize>, pub special: Special }
```

- `Paragraph::spans: Vec<InlineSpan>`、`Document::spans: Vec<BlockSpan>` を足す（どちらも既定は空）。
- 開始と終わりの印（`InlineKind::SpecialStart` など）ではなく範囲にする。印は対応が崩れうるし、行分割の要素が
  増える。範囲なら、正しく入れ子になっているかを組む前に一度だけ確かめられる。
- インラインの範囲の端は、ルビ・割注などの中には置けない（インラインの単位でしか切れない）。字の途中で切りたい
  ときは、入力の層が文字列の要素を分ける。

## 4. 出力の型

```rust
pub struct SpecialItem {
    pub role: SpecialRole,
    pub key: String,
    /// 包む節（`Layout::specials` の番号）。一番外なら `None`。PDF の構造の木を作るのに使う。
    pub parent: Option<u32>,
    /// 行・ページで分かれた断片：ページの番号と、行ごとの矩形（字の枠を合わせたもの）。
    pub fragments: Vec<(u32, Rect)>,
}
```

- `Layout::specials: Vec<SpecialItem>`。原稿の順に並べる。
- 字形の並びに `GlyphRun::special: Option<u32>`（一番内側の節）を足す。節の境で並びを分ける。PDF の出力は、
  これで字形を構造の木の葉に結ぶ。罫・波線・外部オブジェクトにも同じ欄（`special`）を足す。
- 注の本文の段落の節も扱う。親は、合印を包む一番内側の節。ブロックの外部オブジェクトは、包む
  ブロックの節の断片になる。
- ブロックの節の断片は、包むブロックの行の矩形を、ページ・段ごとに合わせたもの。
- `LayoutDiff::specials_changed`。節の矩形が変わったページは `changed` にも入る（字形の並びが変わるため）。

## 5. ページなしのモード

区画はブロックごとなので、ブロックの節は複数の区画にわたる断片になる。断片の番号は区画の番号。

## 6. texlike の記法（案）

- `\special[role=link]{鍵}{中身}`。略記 `\href{URL}{中身}`（鍵を URL にする）、`\mark{中身}`。
- ブロック：`\begin{special}[role=…]{鍵}` … `\end{special}`。
- 鍵の表は texlike では作らない（鍵がそのまま中身。`\href` の URL など）。

## 7. 試験

1. 節を付けても外しても、字の位置と行・ページの切れ目が同じ。
2. 行をまたぐインラインの節は、行ごとの断片になる。ページをまたぐブロックの節も同じ。
3. 入れ子の `parent` が正しい。交差は診断を返して内側を外す。
4. 字形の並びが節の境で分かれ、`special` が一番内側の節を指す。
5. SVG の出力に節の矩形を出す（確認用。`<a>` で包むかは表示の層の判断）。

## 8. 決めたこと

決めたこと：

- 役割は `Link`・`Formula`・`Mark`・`Script`・`Custom` で始める。
- `Script` は言語の種類を持つ。節ごとに書かなければ `Document::script_lang` に従う。
- 表示の層（SVG・Qt）は、節の中身を、使う側が SVG で渡したものとして、節の矩形にそのまま描く
  （Qt は QSvgRenderer）。中身の SVG は使う側が鍵で引く関数で渡す。コアは中身を知らない。
