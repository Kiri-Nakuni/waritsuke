# 原稿の見本

テスト用の記法（[docs/texlike.md](../../docs/texlike.md)）の原稿。機能の見本を兼ねる。`crates/waritsuke-svg/tests/fixtures.rs`
が、ここの原稿がすべて解析の誤りも組版の診断もなく組めることを確かめる（フォントは TeX Live の原ノ味と TeX Gyre の
パスで書いてあり、なければその原稿を飛ばす）。

```bash
cargo run -p waritsuke-svg --bin waritsuke-render -- tests/fixtures/demo-inline-tate.tex out
QMAKE=/usr/bin/qmake6 cargo run -p waritsuke-qt --example editor -- tests/fixtures/demo-objects-yoko.tex
```

| 原稿 | 見せるもの |
|---|---|
| `math-yoko.tex`・`math-tate.tex` | 行中の数式（分数、根号、添え字、和の上下の添え字、色、見出しと注の中の式、LaTeX の式の二行取り） |
| `demo-headings-tate.tex` | 扉（中扉）、別行見出し（大・中・小）、副題、続けて掲げる見出し（`afterlines`）、行取りに収まらない見出し、同行見出し、窓見出し（`textlines`・`lines`）、見出しの約物の空き、`\nofolio`、改丁、漢数字のノンブル |
| `demo-inline-tate.tex`・`demo-inline-yoko.tex` | ルビ（グループ・モノ・熟語・肩付き）、縦中横（中のルビ・添え字）、割注、圏点、字取り、振分け（括弧・画像の括弧・中のルビ・行取り）、添え字、書体（`\textbf`・`\textgt`・`\textstyle`）、`\raise`・`\kern`・強制空白・エスケープ、`\mbox`・`\noindent`・`\newline`、段落のそろえと字下げ、引用、`\par`・`\blankline` |
| `demo-objects-yoko.tex` | インラインの外部オブジェクト（行送りを広げる・回り込ませる）、ブロックの外部オブジェクト、重ねて描くもの（紙・版面・名前のオブジェクトに描く、本文の下・上、`repeat`・`\endoverlay`） |
| `demo-floats-yoko.tex`・`demo-floats-tate.tex` | 浮動体：天地（`top`・`bottom`・`topbottom`）、回り込み（`wrap`）、版面からの位置（`headoffset`・`sideoffset`）、全面（`page`）、見開き（`spread`）、窓（`window`）、`\floatbarrier`、分割禁止のまとまり（`keep`）、長さで指定する行取り（`height`）、位置に依存する文言（`\placeref`）、ページ参照の書式 |
| `demo-table-yoko.tex`・`demo-table-tate.tex` | 表：JLReq の例の罫、小数点・数値のそろえ、本体の行のまとまり（`\hline`）、格子の罫、隅のこま、列の合成・行の合成、背景の色、斜めの線、キャプション、ヘッダー行の繰り返し（縦組の偶数ページ）、縦組の本の中の横組の表、こまの中の注（表の注）、入れ子の表 |
| `demo-columns-yoko.tex` | 二段組、段抜きの見出し、脚注、改段・偶数ページからの改ページ、ローマ数字のノンブルと開始番号 |
| `demo-blocks-yoko.tex` | ブロックの入れ子（引用の中の引用・コードブロック・区切り、箇条書きの項目の中のコードブロック）、囲み（`framed`、背景だけの囲み、ページで分かれた囲み、囲みの中の分けた表）、区切り（`\separator`）、言語を指定したコードブロック（`waritsuke-render --features highlight` か Qt で色分けする） |
| `demo-contents-yoko.tex` | 目次（`\tableofcontents`、目次に載せない見出し）、索引（`\index`・下位の項目・`\printindex`）、行番号（`linenumbers`） |
| `demo-paper-yoko.tex` | 二段組の論文：段抜きの表題の欄（`titleblock`）と要旨（`abstract`）、定理・補題・証明（行末の □）、手書きの参考文献（番号順と著者・年）と `\cite`、URL（`\url`）、定義リスト（`description`）、二段組の行番号（左の段は左、右の段は右） |
| `sample-tate.tex`・`sample-yoko.tex`・`sample-tate-noto.tex` | 縦組・横組の基本（ルビ、縦中横、割注、ぶら下げ） |
| `sample-ruby.tex` | ルビの掛け（熟語ルビの設定） |
| `sample-v040.tex` | 段落のそろえ、圏点、字取り、欧文の段落 |
| `sample-fonts-by-name.tex` | フォントを名前で指定する、上書き・代替のフォント |
| `sample-footnotes.tex`・`sample-notes-*.tex`・`sample-sidenotes.tex`・`sample-parallel-*.tex` | 注（脚注・後注・傍注・頭注、並列注の領域、合印の設定） |

`images/` は外部オブジェクトの見本の画像（ImageMagick で作った単純な図）。
