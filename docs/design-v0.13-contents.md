# v0.13.0 の設計：目次・索引・行番号

状態：決定・実装済み（v0.13.0、2026-12-11）。

## 1. 目的

- 卒業論文・学位論文の目次と、本の索引を、コアだけで組めるようにする。入力の層（テスト用の記法、Markdown）は、
  見出しと索引の項目を書くだけでよい。
- 目次と索引は、マクロや外部の描画・レイアウトで作り替えられることが多い。そのため、作り方を使う側が差し替え
  られるコールバック（[`Generate`](#3-コールバック)）として公開する。コアの組み方は、その既定の実装にする。
- 査読に出す原稿の行番号を、本文の行の外に置けるようにする。

## 2. コアの型

```rust
/// 目次を置く位置。組む前に、文書の見出しから作ったブロックの並びに置き換える。
pub struct Contents {
    /// 載せる見出しの階層（1 から `depth` まで）。
    pub depth: u8,
    /// 見出しとページ番号の間のリーダー（`None` は空けるだけ）。既定は「…」。
    pub leader: Option<Leader>,
    /// 階層ごとの字下げ（階層 1 が先頭。足りない階層は最後の値に 1zw ずつ足す）。既定は 0・1zw・2zw。
    pub indents: Vec<Length>,
}

/// 索引を置く位置。組む前に、文書の索引の項目から作ったブロックの並びに置き換える。
pub struct IndexSpec {
    /// 読みの頭の字のまとまり（「あ」「か」…、欧文は頭文字）ごとに見出しを置くか。既定は置く。
    pub groups: bool,
    /// 欧文の項目を和文の項目より前に置くか。既定は後ろ。
    pub latin_first: bool,
    /// 項目とページ番号の間の空き（既定 1zw）と、ページ番号の区切り（既定「, 」）と範囲（既定「–」）。
    pub gap: Length,
    pub separator: String,
    pub range: String,
}

/// 索引の項目（見えない印）。置いた位置のページを、索引のページ番号にする。
pub struct IndexEntry {
    /// 項目の階層（親の項目から順。`統計!記述統計` なら二つ）。
    pub path: Vec<IndexTerm>,
}

pub struct IndexTerm {
    /// 並べ替えに使う読み（仮名か欧文）。空なら表記を読みに使う。
    pub key: String,
    /// 組む表記。
    pub text: String,
}

/// ページ番号の並び：アンカーの置かれたページを、重なりを除いて昇順に並べ、三つ以上続くページを範囲にする。
pub struct PageList {
    pub names: Vec<String>,
    pub separator: String,
    pub range: String,
    /// 入れる字（エンジンが入れる）。
    pub text: Option<String>,
}
```

- `Block::Contents(Contents)`・`Block::Index(IndexSpec)`・`InlineKind::IndexEntry(IndexEntry)`・
  `InlineKind::PageList(PageList)` を足す。
- `Heading::contents: bool`（既定 `true`）：目次に載せるか。
- ページ番号の字は、今のページ参照と同じに、組んだ結果のアンカーから決めて組み直す。`PageList` は番号の数で幅が
  変わるので、位置に依存する文言と同じく、決め直した字が前と同じになるまで組み直す。

## 3. コールバック

```rust
pub trait Generate {
    /// 目次のブロック。`entries` は文書の順。既定は [`default_contents`]。
    fn contents(&self, spec: &Contents, entries: &[ContentsEntry], settings: &Settings) -> Vec<Block>;
    /// 索引のブロック。`entries` は文書の順（並べ替えていない）。既定は [`default_index`]。
    fn index(&self, spec: &IndexSpec, entries: &[IndexItem], settings: &Settings) -> Vec<Block>;
}

pub struct ContentsEntry {
    pub level: u8,
    /// 見出しの中身（合印・アンカー・カウンタを進める印などを除き、カウンタは決めた字のまま）。
    pub inlines: Vec<Inline>,
    /// 見出しに置いたアンカーの名前（ページ参照に使う）。
    pub anchor: String,
}

pub struct IndexItem {
    pub entry: IndexEntry,
    /// 項目を書いた位置に置いたアンカーの名前。
    pub anchor: String,
}
```

- `Engine::set_generate(Box<dyn Generate + Send>)` で差し替える。差し替えなければ既定の実装。
- 並べ替えとまとまりは `index_order`（読みの比べ方）と `index_group`（まとまりの見出しの字）として公開し、
  差し替えた実装からも使えるようにする。
- 作ったブロックの中のページ番号は、`InlineKind::PageRef`（目次）・`InlineKind::PageList`（索引）で、
  アンカーの名前を指して書く。コアがページを決めて組み直す。
- 作るのは、カウンタを決めた後、組む前の一度だけ（組み直しのたびには作らない）。見出しのアンカーは、目次が
  あるときだけ、見出しの段落の先頭に足す。

## 4. 既定の組み方

- 目次：見出しごとに一段落。階層の字下げで始め、二行目からはさらに 1zw 下げる。ページ番号は行末に右そろえの
  タブで置き、前をリーダーで埋める（JLReq §3.6 のタブ処理）。タブのある段落は伸ばさずに組む。
- 索引：項目ごとに一段落。表記の後ろに `gap` の空きとページ番号を置く。下位の項目は 1zw ずつ下げる。二行目からは
  さらに 1zw 下げる。まとまりの見出しは太字の一行で、前に空き行を一行置く（最初のまとまりを除く）。
- 読みの比べ方（処理系定義。JIS X 4061 を簡単にしたもの）：
  - 一段目：片仮名を平仮名に、小書きの仮名を並字に、濁音・半濁音を清音にそろえ、長音符「ー」を前の仮名の母音に
    する。欧文は小文字にそろえる。
  - 二段目：そろえる前の読み。三段目：表記。
  - 並びは、記号・数字、仮名、欧文の順（`latin_first` なら欧文を仮名の前）。
- まとまり：仮名は行（あ・か・さ・た・な・は・ま・や・ら・わ）、欧文は大文字の頭文字、ほかは「記号・数字」。
- 範囲：同じページは一つにまとめ、三つ以上続くページを「12–14」にする（二つなら「12, 13」）。

## 5. 行番号

```rust
pub struct LineNumbers {
    /// 何行おきに番号を置くか（1 なら全部の行）。
    pub step: u32,
    /// ページごとに 1 から数え直すか（既定 true。false は通し）。
    pub per_page: bool,
    /// 字の大きさ（本文に対する比。既定 0.7）と、版面との空き（既定 1zw）。
    pub size: Scaled,
    pub gap: Length,
}
```

- `Pagination::line_numbers: Option<LineNumbers>`。ページありのモードだけで使う。
- 数える行：本文の流れに置いた字の行（段落・見出し・引用・コードの行）。浮動体・注・表の中・キャプション・空き行・
  区切りは数えない。
- 置く位置：横組は段の左（二段以上の組で最後の段は右）、行の中心に番号の中心を合わせる。縦組は段の上に横書きで、
  行の中心に番号の中心を合わせる。番号は算用数字。

## 6. 入力の記法（テスト用の記法）

- `\tableofcontents[depth=2, leader=…|none]`、見出しの `toc=false`。
- `\index{読み@表記!読み@表記}`（makeindex と同じ形。`@` がなければ表記を読みにする）、
  `\printindex[groups=true, latin=after|before, gap=1zw]`。
- フロントマターの `linenumbers = step=5, restart=page, size=0.7, gap=1zw`（`none` で置かない）。

## 7. 置かないもの

- 索引だけを二段組にすること（本文と違う段組）。`see`（→ ○○を見よ）、ページ番号の太字（主な説明のページ）。
  どちらもコールバックで作れる。
- 目次の中のページ番号の欄の幅をそろえて、題を欄の手前で折り返すこと。
