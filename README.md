# Waritsuke（割付）

Qtからの利用を主目的とした、和文の縦組・横組のインクリメンタルテキストレイアウトライブラリ。

目標はW3Cの「日本語組版処理の要件」（JLReq）の準拠。

原稿の高品質なプレビュー（エディタとは別のウィジェット）を主な用途にする。

1. 文字クラス・空き量・禁則・行の調整は、JLReq の附属書の表をそのままデータとして使う。
2. 行分割は、現状では追い込み優先の貪欲法と、段落全体の費用を最小にする方法（Knuth–Plass の変形）の二つ。
  文書全体最適化（`Mode::Compile`）は、時間と空間の計算量を保証できないので非推奨にした。
3. 差分組版：段落ごとの結果をキャッシュし、編集された段落だけを組み直す。結果は全体を組み直したときと
  一致する（性質テストで確かめている）。
4. コアは Qt にも原稿の記法にも依存しない。原稿の記法の解析は別のクレートにする。

ライセンス：MIT または Apache-2.0。`waritsuke-core` に埋め込まれている
英語のハイフネーションのパターン（Gerard D.C. Kuiken、hyph-utf8）
の著作権の表示は [NOTICE](NOTICE) にある。

## クレート

| クレート | 内容 |
|---|---|
| `waritsuke-core` | Waritsukeの本体。構造化された文書（`Document`）を受け取り、表示リスト（`Layout`）を返す |
| `waritsuke-math` | MathML の行中の式を OpenType の MATH テーブルで組む（`MathMl`、[設計](docs/design-math.md)） |
| `waritsuke-texlike` | テスト用の記法（フロントマター＋LaTeX 風の命令）の解析器（[docs/texlike.md](docs/texlike.md)） |
| `waritsuke-qt` | Qtとの接続用レイヤ（cxx-qtを利用）。QML の項目 `TypesetView` と、QPainter の描画関数（[README](crates/waritsuke-qt/README.md)） |
| `waritsuke-svg` | 表示リストを SVG に描く。原稿を SVG か PDF に書き出す確認用のコマンド `waritsuke-render` も入っている（PDF は `waritsuke-xdv` を使う） |
| `waritsuke-xdv` | 表示リストを XeTeX の XDV に書く（xdvipdfmx で PDF にする） |
| `waritsuke-highlight` | コードブロックの構文の色分け（任意のハイライタとの口と、feature `tree-sitter` の Tree-sitter） |

## 使い方（Rust）

```rust
use waritsuke_core::{Engine, Mode};

// フォントのパスは `base`（原稿のフォルダ）からの相対で、名前はシステムのフォントから探す。
let fonts = waritsuke_texlike::SystemFonts::new();
let doc = waritsuke_texlike::parse(&source)?.into_document(|f| fonts.load(f, base))?;
let mut engine = Engine::new(); // 使い回すと、変わらなかった段落の結果を再利用する
let layout = engine.layout(&doc, Mode::Preview { focus: None });
for page in &layout.pages { /* page.items：字形の並び（フォント、大きさ、向き、位置、文字列、役割） */ }
for d in &layout.diagnostics { eprintln!("{:?}: {}", d.kind, d.message); }
```

`Document` は記法を通さずに直接組み立ててもよい（`Block::Paragraph`、`InlineKind::Text`・`Ruby`・
`TateChuYoko`・`Warichu`・`Emphasis`・`Jidori`・`Kern`・`Space`・`LineBreak`、段落の設定は `Paragraph::style`）。
字の色は `InlineStyle::fill`・`stroke` で付け、`layout.colors` の色の表を番号で引く。

リンク・数式・印・スクリプトなどの構造の節は、段落の中は `Paragraph::spans`、ブロックの並びは `Document::spans`
に、範囲と役割・鍵で書く。節は組版の結果を変えない。組んだ節は `layout.specials` に、行ごとの矩形と包む節
（`parent`）の付いた形で返り、字形の並びは `GlyphRun::special` で一番内側の節を指す。中身（URL・数式の SVG・
スクリプト）は使う側が鍵で引く。SVG（`waritsuke_svg::page_svg_special`）と Qt（`waritsuke_qt::page_specials` と
`paint_svgs`）は、中身の SVG を節の矩形にそのまま描く。

## 使い方（C++、Qt 6・CMake）

Qt の層の `TypesetView`（QML）・`TypesetDocument`・`waritsuke::TypesetWidget`（Widgets）は、C++ の Qt の
アプリからも使える。CMake から `crates/waritsuke-qt` を取り込み、`Waritsuke::Qt` をリンクする（Rust のツール
チェーンが要る。詳しくは [crates/waritsuke-qt/README.md](crates/waritsuke-qt/README.md)）。

```cmake
find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick Widgets Svg)
add_subdirectory(waritsuke/crates/waritsuke-qt waritsuke)
target_link_libraries(app PRIVATE Waritsuke::Qt)
```

## 試す

```bash
# SVG に書き出す（Qt は要らない）
cargo run -p waritsuke-svg --bin waritsuke-render -- tests/fixtures/sample-tate.tex out
# PDF に書き出す（同じコマンドに --pdf を付ける。TeX Live の xdvipdfmx が要る。できるのは out/doc.pdf）
cargo run -p waritsuke-svg --bin waritsuke-render -- --pdf tests/fixtures/sample-yoko.tex out
# Qt のプレビュー（要件は crates/waritsuke-qt/README.md）
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example preview -- tests/fixtures/sample-tate.tex
# テスト用のエディタ（左に原稿、右にプレビュー。保存もできる）
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example editor -- tests/fixtures/sample-tate.tex
```

PDF を開いたときの見開きの並べ方やページを送る方向は、`--pdf` の後ろの `--layout=spread-cover`・`--direction=rtl`
などで指定できる。縦組の PDF のコピーと検索には制限がある。ほかの制限と合わせて [LIMITATIONS.md](LIMITATIONS.md) に
書いた。

機能ごとの見本の原稿は [tests/fixtures](tests/fixtures/README.md) にある。

テストの一部は実際のフォント（既定は TeX Live の原ノ味明朝と TeX Gyre Termes）を使う。別のフォントを使うときは
`WARITSUKE_TEST_JA_FONT`・`WARITSUKE_TEST_LATIN_FONT` にパスを指定する。フォントがなければそのテストは飛ばす。

```bash
cargo test            # Qt の層を除く
cargo test --release  # 速い
```

## 状況

| 版 | 内容 | 状況 |
|---|---|---|
| v0.1.0 | 文字クラス・空き量・禁則・行の調整、ルビ、二つの行分割、ページあり・なし、差分組版 | 済 |
| v0.2.0 | 縦中横、ぶら下げ組 | 済 |
| v0.3.0 | 割注 | 済 |
| v0.4.0 | 圏点、そろえ、字下げ・字上げ、字取り、段落末尾処理、欧文のハイフネーション | 済 |
| v0.5.0 | JLReq が挙げる別の方法を選べるようにする（[LIMITATIONS.md §4](LIMITATIONS.md)）、強制改行 | 済 |
| v0.6.0 | 空き行、続けたダッシュの罫、別行見出し（行取り）、添え字、文字の選択とコピー、C++・CMake の入口 | 済 |
| v0.7.0 | 版面とページの土台（位置で組むページ、別行の引用、改ページ、柱・ノンブル、段組）、フォントの名前での指定と代替のフォント、CI | 済 |
| v0.8.0 | 注（合印、後注、脚注、傍注、頭注） | 済 |
| v0.9.0 | 行組版の残り（見出しの残り：副題・同行見出し・扉、添え字の残り、書体、段落のそろえの既定、ノンブルを置かないページ）。上書き・代替のフォントと名前でのフォントの指定は先に入れた | 済 |
| v0.10.0 | 外部オブジェクト（何行かを持つインラインの箱、ブロック、重ねて描くもの、ページの領域の公開）、振分け、窓見出し | 済 |
| v0.11.0 | 文書全体最適化（行分割とページの同時決定）と浮動体、見開きの制約、位置に依存する文言、タブ | 済 |
| v0.12.0 | 組んだ結果から決まる文言の残り（カウンタ、見出し・浮動体の番号とその参照、浮動体のキャプション）、字の色、構造の節（リンク・数式・印・スクリプト）、ページなしのモードのブロックごとの区画、`Mode::Compile` の非推奨 | 済 |
| v0.13.0 | 表（JLReq §4.4）、飾りの線の太さ・色と斜めの線、コードブロックと構文の色分け、中央の浮動体、単位記号・量記号、ブロックの入れ子・囲み・区切り、URL の改行、目次・索引・行番号、テスト用の記法での論文の組版（表題の欄・要旨・定理と証明・参考文献・定義リスト） | 済 |
| v0.13.1 | XDV の出力（xdvipdfmx で PDF にする） | 済 |
| v0.13.0 の後 | Markdown の入力の層（版の番号は未定） | 予定 |
| v0.14.0 | PDF の直接の出力（xdvipdfmx を使わない） | 予定 |
| v0.14.0 の後 | 別行の数式と式番号、参考文献のデータベース（BibTeX）、脚注のページごとの番号（版の番号は未定） | 予定 |
| v0.14.0 の後 | PDF/UA-1（タグ付きの PDF。版の番号は未定） | 予定 |
| v0.15.x | JLReq の残り | 予定 |
| v1.0.0 | コードのリファクタ、API と文書の整備、漢文など用の拡張ができるかの検査 | 予定 |

版ごとの中身と順の理由は [要件定義 §1.1](https://github.com/Kiri-Nakuni/waritsuke/wiki/Requirements)（Wiki） にある。

今の制限（JLReq との違い、近似、解釈を決めた所、まだない機能）は [LIMITATIONS.md](LIMITATIONS.md) にまとめてある。
JLReqとの違いはv1.0.0までに解消する。

## 文書

| 文書 | 内容 |
|---|---|
| [要件定義](https://github.com/Kiri-Nakuni/waritsuke/wiki/Requirements)（Wiki） | 要件定義、版の計画 |
| [設計](https://github.com/Kiri-Nakuni/waritsuke/wiki/Design)（Wiki） | 設計（型、処理の流れ、差分組版、実装の状況） |
| [docs/jlreq-rules.md](docs/jlreq-rules.md) | JLReq の規則の書き出し（試験の期待値の出典） |
| [docs/texlike.md](docs/texlike.md) | テスト用の記法 |
| [LIMITATIONS.md](LIMITATIONS.md) | 今の制限 |
| [CHANGELOG.md](CHANGELOG.md) | 変更の記録 |
