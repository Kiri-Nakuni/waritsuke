# 変更の記録

版の付け方は [要件定義 §4.1](https://github.com/Kiri-Nakuni/waritsuke/wiki/Requirements)：0.x の間は、互換を壊す変更で 0.y の y を、
それ以外で z を上げる。組版の結果が変わる変更は必ずここに書く。

## 未公開

### 追加

- 別ノンブル `Block::Folio`（`Numbering`）：次の要素のページからノンブルを数え直す（前付は i, ii、本文は 1, 2 など）。
  ページ参照・目次・索引も数え直した番号を使い、索引のページの範囲は数え直す所をまたがない。本の中の位置と、
  数え方を別に持つ `FolioMark` は変わらない。テスト用の記法は `\folio[start=…, style=…, order=…]`。
- 新しいクレート `waritsuke-math`：MathML の数式を、MATH テーブルのあるフォントで組み、寸法・字形・矩形で返す
  `MathFont::layout`。フォントにない字は `FormulaProblem::MissingGlyph` で知らせる。
- 行中の数式 `InlineKind::Formula`。組み手を `Engine::set_formulas` で指定する。SVG・Qt・XDV は
  `Page::primitives` で式の字形と罫を描く。テスト用の記法は `mathfont` と `\formula`。
- `\formula` の `lines` で本文・引用の式の行取りを指定できる。`mode=tex` では LaTeX の数式を
  `pulldown-latex` で MathML に直す。Qt は式全体を選んで代替テキストか元の式をコピーできる。
- `waritsuke-xdv` で、PDF の開き方を指定できる。`write_with` に渡す `Options` の `direction`（ページを送る方向）・
  `page_layout`（見開きなどの並べ方）・`page_mode`（開いたときの画面）・`open`（開くページと倍率）。どれも既定は
  指定なし。`waritsuke-render --pdf` では `--direction=rtl --layout=spread-cover` などと書く。
- 縦書きとして整形した字形の印 `GlyphRun::vertical`。縦中横と倒した欧文は `false`。
- 設計の提案：数式（`docs/design-math.md`）、参考文献のデータベース（`docs/design-bibtex.md`）、ノンブルの切り替えと
  脚注のページごとの番号（`docs/design-page-counter.md`）。

### 変更

- `waritsuke-xdv` は、縦組の和文を縦書きのフォント（Identity-V）で書く。見た目は変わらない。PDFium（Chrome）・PDF.js・
  Okular で、縦組のページの全体をコピーすると、行が原稿の順に並ぶ（これまでは行の順や文字が崩れた）。
  Okular など poppler のソフトのために、読む順の見えない行をページに足す（`Options::poppler_text`。既定で有効）。
- 互換を壊す変更。数式用の `FontSet::math` を追加した。構造体を直接作るときは、使わなければ `None` を指定する。
- 互換を壊す変更。`MathFont::layout` に `display: bool` を加え、返す型を `Result<FormulaLayout, Error>` に変えた。
  字形と罫は `FormulaItem`、組んだときの問題は `FormulaProblem` で返す。

## 0.13.1（2026-12-14）

### 追加

- 新しいクレート `waritsuke-xdv`：組んだ結果を XeTeX の XDV（ID 7）に書く `write`。xdvipdfmx で PDF になる。
  字形は文字列付きの字形の並び（PDF の文字の情報になる）、罫・線分・波線・外部オブジェクト（xdvipdfmx が読める
  画像）・色・紙の地の色・紙の大きさ・リンク（URI とアンカーのページ）を書く。フォントと外部オブジェクトの
  ファイルは `Resources`（`Files` はフォントをフォルダに書き出す）。不透明度・字の輪郭の線・外部オブジェクトの
  切り抜きは書かず、`Warning` で知らせる。
- `waritsuke-render --pdf`：XDV を書き、xdvipdfmx で PDF にする。

## 0.13.0（2026-12-12）

### 追加

- コードブロック `Block::Code`（`CodeBlock`・`CodeLine`・`CodeStyle`）：字を詰めず（書記素ごとの単位、間の伸び縮み
  なし）、タブを桁で展開し、既定では合字・文脈に応じた代替字形（`liga`・`clig`・`dlig`・`calt`）を切って組む。
  折り返しは空白の後ろを優先し、続きの行は行頭の字下げの幅だけ下げる（`wrap = false` で折り返さない）。行番号、
  背景のベタ塗り（行ごとの罫を一つにまとめる）、和文の字の幅（`JaWidth`：フォントのまま・欧文 2 字分・5/3 字分）。
  `keep_lines` 行以下なら段・ページで分けない。字のない行（空行）も、行番号がなくてもコードの一行分を取る。
- OpenType の機能 `InlineStyle::features`（`FontFeature`）と、字を詰めない段落 `ParagraphStyle::verbatim`（`Verbatim`）。
- 中央の浮動体 `FloatArea::Here`：参照の位置の段に入ればその位置に、入らなければ次の段の天に置く。前に置き待ちの
  浮動体（全面・見開きの浮動体を含む）があれば、それを追い越さない。文書全体最適化では
  天地どちらでもよい浮動体として組み、`Message::HereFloatInCompile` を返す。
- 単位記号と量記号 `InlineStyle::role`（`TextRole::Unit`・`TextRole::Quantity`）：単位記号は JLReq の cl-25 として
  組み（前の数字・量記号との間は四分アキ、単位の中では改行せずハイフネーションもしない、横組の単位の中の中点の
  前後はベタ）、量記号は後ろの後置省略記号との間で改行せず空けない（附属書 C.2 の注 11、E.2 の注 10）。
  `Rules::break_before_unit`（既定 `true`）を切ると、数字・量記号と単位記号の間で改行しない。
- 新しいクレート `waritsuke-highlight`：構文の色分け（`Highlighter`）と `Theme` からコードブロックを作る `code_block`。
  feature `tree-sitter` で Tree-sitter の `TreeSitter`、feature `languages` で同梱の文法（どれも MIT：Rust・C・C++・
  Python・JavaScript・Bash・JSON。`TreeSitter::bundled`、言語の別名 `TreeSitter::alias`）。既定の表
  `Theme::light`。組んだ文書のコードブロックを後から色分けする `highlight_blocks`。
- Qt の層のプレビューとエディタで、コードブロックを色分けする（同梱の文法と `Theme::light`）。`waritsuke-render` は
  feature `highlight` で色分けする。
- テスト用の記法：`\qty{数}{単位}`・`\unit{単位}`・`\quantity{量記号}`、フロントマターの `unitbreak`。
- 段抜きの引用 `Quote::span`：段組のとき、引用をすべての段にわたって置く（論文の要旨・表題の欄）。前の本文は
  段抜きの見出しと同じに折り返し、引用の中の注は後ろの段の脚注に回す。
- 行末寄せの空き `InlineKind::Fill`（TeX の `\hfill`）：行の残りの空きをすべてここに入れる。ここでは改行せず、
  この空きのある行はほかの字間を伸ばさない。
- ブロックの入れ子：引用 `Quote` の中に、段落のほか、入れ子の引用（字の大きさは掛け合わせ、字下げ・字上げは
  足す）・コードブロック・その場に置く表・ブロックの外部オブジェクト・区切り・空き行を置ける（引用の字下げ・字上げの
  間に置く）。浮動体はふつうの浮動体として置き、見出しは引用の段落として組み、ほかのブロックは無視する（どちらも
  `Message::BlockInQuote`）。`Quote::of_paragraphs`・`Quote::paragraphs`（入れ子の段落をたどる）。
- 囲み `Quote::frame`（`Frame`：罫・背景の塗り・罫の内側の空き）：中身を罫と空きの内側に置き、前後の要素との間に
  罫と空きの分を取る。段・ページで分かれたら、分かれたそれぞれを四辺の罫で閉じる（処理系定義）。
- 区切り `Block::Separator`（`Separator`：行取り・罫・長さ）：行取りの領域の中央に、行長の中央に罫を置く
  （Markdown の水平線）。
- URL の字 `TextRole::Url`：ハイフネーションをせず、ハイフンを足さずに The Chicago Manual of Style の位置
  （`//` の後ろ、`/`・`.`・`-`・`_`・`?` などの前、`=`・`&` の前後）で改行する。
- 目次 `Block::Contents`（`Contents`）と索引 `Block::Index`（`IndexSpec`）：組む前に、文書の見出しと索引の項目
  （`InlineKind::IndexEntry`・`IndexEntry`・`IndexTerm`）からブロックを作り、ページ番号は組んだ結果から決めて
  組み直す。作り方は `Engine::set_generate`（`Generate`。目次は `ContentsEntry`、索引は `IndexItem` を受け取る）で
  差し替えられ、既定は `default_contents`・`default_index`。読みの比べ方 `index_order` とまとまり `index_group`。
  ページ番号の並び `InlineKind::PageList`（`PageList`：同じページをまとめ、三つ以上続くページを範囲にする）。
  目次に載せるか `Heading::contents`。
- 行番号 `Pagination::line_numbers`（`LineNumbers`）：本文の流れに置いた字の行を数え、段の外に番号を置く。
- カウンタの値の縦中横 `CounterText::tcy`・`CounterRefText::tcy`：縦組で、値の中の半角の英数字の並びを縦中横にする。
- テスト用の記法：論文の部品。`\begin{titleblock}`（表題の欄）・`\begin{abstract}`（要旨）と `quote` の `span=all`、
  `\newtheorem` と定理の類の環境・`\begin{proof}`（行末の □）、`\hfill`、手書きの参考文献
  （`\begin{thebibliography}[style=number|author]`・`\bibitem`・`\cite`）、`\counter`・`\counterref` の `tcy`。
- テスト用の記法：`\tableofcontents[depth, leader]`・見出しの `toc`、`\index{読み@表記!…}`・
  `\printindex[groups, latin, gap, separator, range]`、フロントマターの `linenumbers`。
- テスト用の記法：`\url{…}`（URL の字をリンクの構造の節で包む）、定義リスト `\begin{description}[width, gap]` と
  `\item[見出し語]`。
- テスト用の記法：引用（`quote`・`abstract`・`titleblock`）の中の入れ子の引用・コードブロック・表・図版・空き行、
  箇条書きの項目の中のブロック（項目の下げの引用に包む）、囲み `\begin{framed}` と `quote` の
  `frame`・`rule`・`rulecolor`・`background`・`padding`、区切り `\separator[lines, length, rule, color]`。
- テスト用の記法：`\begin{code}[lang=…, numbers=…, wrap=…, tab=…, jawidth=…, background=…, keep=…, features=…]`、
  `\code{…}`、フロントマターの `codefamily`、`\textstyle{features=+calt -liga}`。
- 表 `Block::Table`（`Table`・`TableColumn`・`TableRow`・`TableCell`・`Corner`・`TableStyle`・`TableRules`・`TableRule`・
  `RuleWeight`・`CellPadding`・`CellAlign`・`CellVAlign`・`ColumnWidth`・`TablePlacement`、JLReq §4.4）：
  - こまは小さな版面として組み、中身は段落・引用・コードブロック・その場に置くブロックの外部オブジェクトの並び
    （図版のキャプションは、こまの段落として図版の前か後ろに置く。ほかのブロックは `Message::BlockInTableCell` を返して無視する）。行の中のこまは、上の行から行の合成で
    つながった列を飛ばして並べ、列の数を超えたこまは捨てる（`Message::TableCellsDropped`）。行の合成はヘッダー・
    本体のまとまり・フッターの区分の終わりで切る（区分をまたげば `Message::TableSpanClipped`）。
  - 表の字は既定で本文の 8/9、こまの中の行間は表の字の二分。字詰め方向の余白は二分、行送り方向の余白は見える
    罫との間が二分、見えない罫との間が四分。
  - 列の幅は中身の最も長い行から決め、行長に入らなければ自然な幅と最小の幅の差に比例して縮める（縮めきれなければ
    `Message::TableTooWide`）。決めた幅（`Fixed`）・比で分ける幅（`Ratio`）も書ける。入るときは中身から決めた列の
    幅を表の字の大きさの整数倍に切り上げる。字の位置・数値でそろえる列は、そろえた行の全体（そろえる位置の前の
    最大と後ろの最大の和）が入る幅にする。
  - 罫は JLReq の例を既定にする（表の上の辺は中細罫、ヘッダー行の後ろ・まとまりの間・フッター行の前・表の下の辺は
    表罫、縦の罫と本体の行の間はなし）。`grid`・`none` の型と、こまの辺ごとの上書き（隣のこまと接する辺は
    太い方）、斜めの線（`╲`・`╱`）、背景の色。
  - そろえ：行頭・中央・行末・均等割り・字の位置（小数点など）・数値（最も長い行をほぼ中央に置き、ほかはその
    末尾にそろえる）。ヘッダー行のこまは、字の位置・数値でそろえる列でも中央。行送り方向のそろえ。
  - 隅のこま：斜めの線で分け、二つの隅に列の見出しと行の見出しを置き、線が見出しの間を通るように大きさを決める。
  - 表の組方向（`TableStyle::direction`）とこまの組方向。本文と組方向の違う表は分けない一つの箱にし、組方向の
    違うこまは折り返さない。
  - 置き方：分けてよい表（既定）は本体の行のまとまりの境で段・ページに分け（行の合成でつながった行は分けない。
    キャプション・ヘッダー行・最初のまとまりの間でも分けない）、後ろの部分の先頭にヘッダー行を繰り返す。縦組の
    本では偶数ページの最初の段の先頭だけに繰り返す（`TableStyle::repeat_head_always` ですべて）。分けた位置の罫は、
    前の部分の末尾を見えなくし、後ろの部分の先頭は見える罫にする（替えた罫が元の罫より太ければ、その分こまを
    下げ、割り付けでもその分を取る）。空の段にも入らない部分はそのまま置き、`Message::TableTooTall` を返す。
    分けない表と、浮動体の表も書ける。回り込む浮動体の表は、本文が避ける側に寄せる。
  - キャプションと表の注（表の幅に入れば表の幅、入らなければ行長で組む）。
  - 構造の節：組版のエンジンが表・行・こま（ヘッダーのこまは `SpecialRole::TableHeader`）の節を付ける。
  - 表の注：こま・キャプション・隅の見出し（入れ子の表のものも）の注は、表ごとに 1 から番号を振り、本文の注と
    同じ合印を置いて、表に書いた注の後ろに置く（番号の後ろは表の注の字の全角アキ、2 行目以下は全角下げる）。
    脚注の領域・後注には置かず、本文の注の番号も進めない。
  - 入れ子の表：こまの中に表を置ける。こまの組方向で、分けない一つの箱として組み、こまのそろえで寄せる。列の幅は、
    自然な幅と最小の幅を内側の表から、使える長さ（こまの中身の幅）を外側の表から決める。表と組方向の違うこまの中、
    こまと組方向の違う表は置かない（`Message::NestedTableDirection`）。
- 表示の要素の線分 `DisplayItem::Line`（`LineItem`）：表の斜めの線。SVG と Qt で描く。飾りの `Canvas::line` と、
  色を付けた矩形 `Canvas::rule_filled`。
- テスト用の記法：`\begin{table}[…]`（`&`・`\\`・`\hline`）、`\cell[…]{…}`、`\corner{…}{…}`。表の終わりを探すとき、
  区切りを探すときと同じに、コードブロックの中身は読み飛ばす。

### 変更（互換を壊す）

- `Pagination` に `line_numbers`、`Heading` に `contents` を足した（構造体の式で作る所は直す）。
- `Quote::paragraphs`（段落の並び）を `Quote::blocks`（ブロックの並び）に替えた。段落だけの引用は
  `Quote::of_paragraphs` で作り、中の段落は `Quote::paragraphs()` でたどる。

### 変更

- 欧文用文字と後置省略記号（cl-13。`°`・`℃` など）の間で改行してよい（附属書 C.2 の注 11。前は一律に改行しなかった）。
  量記号（`TextRole::Quantity`）の後ろは改行しない。
- 回り込む浮動体の横の行の行長を、本文の字の大きさの整数倍に切り下げる（余りは浮動体との空きに足す。JLReq
  §4.3.3・§4.3.4）。
- 文書の終わりで置き待ちの天の浮動体を後ろのページに置くとき、置き待ちの全面・見開きの浮動体を先に置く（ページの
  途中で新しいページを始めるときと同じ順）。

## 0.12.0（2026-12-11）

### 追加

- 字の色：`InlineStyle::fill`・`stroke`（`Fill`・`Stroke`、不透明度は塗り・線の側に持つ）。色は指定のまま
  （正典）と、組版が作る正規の形（外典 `Apocrypha`：灰・sRGB・CMYK・XYZ(D50)）の組で、`Layout::colors` の色の表に
  一つずつ置き、表示リストの字形の並び・罫・波線は `Paint` で表の番号を指す。傍線・取り消し線・波線とダッシュの
  間の罫は字の塗りで引く。色を使わない文書の結果は変わらない。`LayoutDiff::colors_changed`。
- 背景のベタ塗り `InlineStyle::background`：行の中の範囲を行の和文の字の大きさの枠で塗り、字の下に罫
  （`DisplayItem::Rule`）として置く。続く要素の同じ塗りは一つにまとめる。網・枠などは重ねて描くものに任せる。
- ページの地の色：`PageSpec::color` と、ページごとに変える `Block::PageColor`（次のブロックの最初の行が載る
  ページから）。`Page::color` に入り、SVG と Qt は紙の全体を塗る（本文の下に重ねるものより下）。字の位置は変えない。
- テスト用の記法：色（CSS の名前付きの色・xcolor の色空間と混ぜる式、フロントマターの `color`・`pagecolor`、
  `\textcolor`・`\colorbox`・`\pagecolor`・`\nopagecolor`、`\textstyle` の `color`・`opacity`・`stroke`・
  `strokewidth`・`strokeopacity`・`background`）、構造の節（`\special`・`\href`・`\mark`・`\begin{special}`、
  フロントマターの `scriptlang`）、外部オブジェクトの `media`・`descent`、`\disc` の `pre`・`post` の中の `\object`。
- 独自の色空間 `Color::Custom` の言い換え `Engine::set_custom_colors`。代わりの色は入れ子でもたどり、どこでも
  作れなければ黒にして `Message::ColorUnresolved` で知らせる。
- SVG と Qt の描画が字・罫・波線の色と不透明度、字の輪郭の線を描く。
- 構造の節：`Paragraph::spans`（`InlineSpan`）・`Document::spans`（`BlockSpan`）に、範囲と `Special`（役割
  `SpecialRole`：`Link`・`Formula`・`Mark`・`Script { lang }`・`Custom` と鍵）を書く。入れ子にでき、交差・空・範囲外の
  節は外して `Message::SpecialCrossing`・`SpecialOutOfRange` で知らせる。組んだ節は `Layout::specials`
  （`SpecialItem`：包む節と、行ごとの断片の矩形）に返り、`GlyphRun::special` が一番内側の節を指す。字形の並びは
  節の境で分かれるが、字の位置と行・ページの切れ目は変わらない（節のない文書の結果は前と同じ）。
  `Document::script_lang` はスクリプトの既定の言語の名前。`LayoutDiff::specials_changed`。注の本文の中の節も扱う（親は、
  合印を包む一番内側の節）。
- 罫・波線・外部オブジェクトの `special`（`RuleItem::special`・`Wave::special`・`PlacedObject::special`）：包む一番内側の
  節。傍線・取り消し線・背景の塗りは節の境で分かれる。ブロックの外部オブジェクトの矩形は、包むブロックの節の断片に
  なる。
- SVG の `page_svg_special` と Qt の `page_specials`・`paint_svgs`：節の中身の SVG を節の矩形にそのまま描く。Qt の層は
  Qt Svg を使うようになった（CMake の `find_package` に `Svg` が要る）。

### 変更（互換を壊す）

- ページなしのモードの出力の区画（`Page`）を、一定の行数（20 行）ごとから、ブロック一つずつに変えた。区画の
  大きさは中身に合わせる（横組は高さ、縦組は幅）。文書の末尾にまとめる後注・脚注も一つの区画になる。ブロックを
  またぐ行の位置は、区画を続けて並べれば前と同じ。
- `Mode::Compile` を非推奨にした（文書の上だけ。外すのは後の版）。

- `Paragraph`・`Document` にフィールド（`spans`、`script_lang`）を足したので、構造体リテラルで作っている
  コードは互換を壊す。

- `InlineStyle`・`ParagraphStyle` と、表示リストの `Layout`・`Page`・`GlyphRun`・`PositionedGlyph`・
  `PlacedObject`・`Wave` を `non_exhaustive` にした。`DisplayItem::Rule` は `RuleItem`（矩形と塗り）を持つ。

- 原稿順のカウンタ、親を進めたときの従属カウンタのリセット、ラベルによる番号の前方・後方参照。
- ブロックの外部オブジェクトに段落のキャプションを付けられる。浮動体と一緒に移動し、回り込みの行取りにも含める。キャプションの脚注は本文の脚注と同じ注領域に置く。
  ページなしのモードでもブロックの外部オブジェクトの行方向の揃えを反映する。

- 任意の改行位置 `InlineKind::Discretionary { pre, post, nobreak }`（TeX の `\discretionary`）。改行しなければ
  `nobreak`、改行すれば前の行の末尾に `pre`、次の行の先頭に `post` を組む。行頭の「々」を元の漢字に戻す、字の増える
  ハイフネーションに使う。改行の罰 `penalty` も書ける（`InlineKind::FORBID_BREAK` 以上は改行しない）。テスト用の
  記法の `\disc[penalty=…]{pre}{post}{nobreak}`。
- 行頭に来た「々」を前の漢字に戻す規則 `Rules::restore_iteration_mark`（既定は戻さない）。テスト用の記法の
  `restoreiteration = true`。`Rules` にフィールドを足したので、構造体リテラルで作っているコードは互換を壊す。
- 行の調整の方針 `Rules::adjust`（`LineAdjust`：追い込み優先（既定、これまでと同じ）・追い出し限定。JLReq §3.8.2）。
  追い出し限定は字間を詰めず（欧文間隔も詰めない）、空けて揃える。テスト用の記法の `adjust = pushin|pushout`。
  `Rules` にフィールドを足したので、構造体リテラルで作っているコードは互換を壊す。
- 基準線に置くインラインの外部オブジェクト `InlineObject::descent`（数式の深さ）。`Some` なら、箱の後ろの端を基準線
  （横組は和文の基準線、縦組は行の中心線）から深さだけ後ろに置く。`None` はこれまでと同じ。
- 外部オブジェクトの中身の種類 `Object::media`（MIME の型。表示リストの `PlacedObject::media` に渡す。コアは使わない）。
- 任意の改行位置の `pre`・`post` に外部オブジェクトを置ける（`DiscPart`）。改行した行に置き、`lines` で行送りを広げる。
- キャッシュのファイルへの保存（`cache` feature）：`Engine::save_cache`・`Engine::load_cache`。段落の中間表現と行分割を
  書き出し、開き直した文書でも変わった段落だけを組み直せる。ヘッダー（形式の番号とクレートの版）が合わなければ読まない。
- `Document::numbered_paragraphs`（段落の番号の順の段落）と `Document::paragraph_in`（原稿の範囲にかかる段落の番号）。

### 変更（互換を壊す）

- 診断の文を型にした：`Diagnostic::message` を `String` から `Message`（文ごとの変種と、文に埋める値）にした。
  `Display` は既定の ja-JP の文（これまでと同じ文）。ほかの言語にするには `Localize` を実装して `Message::text` に
  渡す（`None` を返した文は ja-JP になる）。`serde` では、文ではなく変種と値を書き出す。
- `InlineKind::Discretionary` の `pre`・`post` を `Vec<DiscPart>` にした（文字列は `DiscPart::from_text`）。
  `InlineObject`・`Object`・`PlacedObject` にフィールドを足したので、構造体リテラルで作っているコードは互換を壊す。
- 構造体リテラルに `Document::counters` と `BlockObject::caption` が必要になる。省略していた文書ではそれぞれ `vec![]` と `None` を指定する。
- `Settings`・`NoteSettings`・`Pagination`・`FolioMark` を `#[non_exhaustive]` にした。`Settings::new`・
  `NoteSettings::for_direction`・`Pagination::for_direction`・`FolioMark::new` で作ってフィールドを書き換える。
- `Rules`・`HeadingRules`・`RubyRules`・`Numbering`・`Relayout`・`CompilePenalties` を `#[non_exhaustive]` にした。
  これからはフィールドを足しても互換を壊さない。クレートの外では構造体リテラル（`..Default::default()` を含む）で
  作れないので、`Default::default()` から作ってフィールドを書き換える。

### 修正

- panic を直した：語の最後の英字が ASCII でない語のハイフネーション（`A café.`）、行送りが 0 のときの長さで指定した
  外部オブジェクトの行数。テスト用の記法は、正でない `fontsize`・`jafontscale` と、あふれる長さを誤りにし、
  箇条書きの番号のあふれでは止まる。
- Qt のエディタの保存：一時ファイルに書き、全部書けたときだけ置き換える（`QSaveFile`）。書けなければ保存済みにしない。
- Qt の描画：ページを中央に置いたとき、図版の描く範囲を限る矩形（見開きの図版など）がずれていた。
- SVG の書き出し（`waritsuke-render`）：原稿と別のフォルダに書き出すと相対パスの画像が見えなかった。書き出し先から
  見たパスにする（`page_svg_with`）。
- 文書全体最適化：段落の行数と行長を削られた行の数が違う状態を一つにまとめていたので、段落の変種の制限
  （`looseness`）の枝刈りが、残った状態によって変わり、最適でない組み方を選ぶことがあった。別の状態にする（浮動体の
  見本で時間は約 2 倍。見本の組み上がりは変わらない）。
- 最低の Rust の版を、実際に使っている構文（let-chains）に合わせて 1.88 にし、CI で確かめる。
- Qt のエディタ：カーソルの行から決める段落の番号（`focus`）が、副題のある見出し・ブロックの外部オブジェクト・改ページ
  などの後ろでコアの数え方とずれ、カーソルの前の段落を `focusbreak` の方式で組んでいた。原稿を読んで、コアの段落の
  番号で決める（`TypesetDocument::paragraphAt`）。
- Qt の描画：装置の上で 48px を超える字（300dpi の画像に書き出した大きい見出しなど）が描かれないことがあった。
  大きい字は字の輪郭をパスにして塗る。
- タブ：タブの前で改行するとき禁則を見ず、行頭に「。」を、行末に「「」を置いていた。タブを挟む字で改行できるかを
  決め、できなければ行の中の改行できる最後の字間まで戻して次の行へ送る。
- 欧文：結合文字（`Cafe` ＋ U+0301）を前の字から分け、和文として組んでいた。書記素で分ける。
- 欧文：語の中のアポストロフィ（`don’t` の U+2019）を閉じ括弧として扱い、語を分けていた。欧文の字に挟まれたものは
  語の一部にする。
- 欧文：語の中のハイフン（`well-known`）の後ろで改行できなかった。ハイフンを足さずに改行してよい位置にする。
- 字取り：欧文の語の中（ハイフネーションの位置）も空けていた。語の中は空けない。
- 欧文：合字（`ffi` など）の中のハイフネーションの位置で改行できず、任意のハイフン（`of\-fice`）があっても行から
  あふれていた。合字を任意の改行位置にし、改行したら前の部分とハイフン、後ろの部分を組み直して置く。
- 欧文：書式の境目（傍線・取消線を引いた要素の始まりなど）で、続く字の間のカーニングがなくなっていた（`A` と
  傍線の `V` で 1.5pt ほど広い）。同じフォント・大きさの本文の字が続くときは、その二字のカーニングを入れる。
- ハイフン類（cl-03）：全角の字形の ‐（U+2010）を四分、゠（U+30A0）・–（U+2013）を二分の箱にする（横組）。

## 0.11.1（2026-12-06）

### 追加

- 任意のハイフン（U+00AD）：欧文の語の中の U+00AD を、そこだけで分ける位置にする（字形は置かず、改行したときだけ
  ハイフンを置く。パターンは使わず、`Rules::hyphenate` によらない）。これまでは字として組んでいた。テスト用の記法の `\-`。

## 0.11.0（2026-12-05）

### 追加

- 別行見出しの行取りの中の位置 `Heading::offset`（行取りの始めからの距離。はみ出すなら後ろに重ねる）と、副題の
  主見出しとの間 `Subtitle::gap`。テスト用の記法の見出しのキー `offset`・`subgap` と、副題の書体
  `subfamily`・`subweight`・`subwidth`・`subshape`。
- 従属フォント：`FontSet::links`（`FamilyLink`）。ファミリーにない部分（和文・欧文）を、指定したファミリーの書体で組む。
  テスト用の記法の `facelink`（既定は `sans` の和文を `gothic`、`gothic` の欧文を `sans`）。
- 段組の行数をそろえるかの指定 `Columns::balance`（テスト用の記法の `columnbalance`）。
- 傍線（下線）と打ち消し線：`InlineStyle::side_line`・`strike`（`LineStyle`：直線・波線）。直線は `DisplayItem::Rule`、
  波線は新しい `DisplayItem::Wave`（`Wave`、点の列は `Wave::centerline`）。傍線は横組で字の下、縦組で字の右（回した
  欧文は左）。テスト用の記法の `\uline`・`\uwave`・`\sout` と `\textstyle` の `sideline`・`strike`。SVG と Qt で描く。
- タブ処理（JLReq §3.6）：`InlineKind::Tab` と `Paragraph::tabs`（`TabStop`、タブ種 `TabAlign`、リーダー `Leader`：字の
  繰り返しと、途中で断てる画像の繰り返し）。画像を断つ範囲は `PlacedObject::clip`、リーダーの字は `RunRole::Leader`。
  テスト用の記法の `\tab`・`\tabstop`。SVG と Qt で断った画像を描く。
- 箇条書き：`InlineKind::ListLabel`（`ListLabel`、中身 `LabelContent`：文字列（`LabelPart`：縦中横の部分を含められる）
  か画像、欄の中のそろえ `LabelAlign`）。
  段落の全行を欄と間の分だけ下げ、1 行目の前の欄にラベルを置く。ラベルは行の途中と同じ空きで組み（中点の前後の
  四分など）、欄より長ければ 1 行目の本文を送る。テスト用の記法の `itemize`・`enumerate`（番号の書式、番号の縦中横 `tcy`（直後のピリオドを含む）、
  入れ子）と `\item[…]`（ラベルの上書き。縦中横・ルビを書ける）。

- 文書全体最適化（コンパイルの方式、要件 §3.4）：`Mode::Compile`。本文の段落の行分割と、ページ・段への割り付けを
  行単位の動的計画法で同時に決める。費用は行の demerits（段落最適化と同じ）、孤立行（段落の最初の行だけが段の
  末尾に残る、最終行だけが次の段へ出る）の罰、段を移るときに残した空き行の罰。見出し・引用・注・中扉の中の
  段落、回り込ませる行、タブのある段落の行分割は段落最適化のまま。浮動体はまだない。`waritsuke-render --compile`。
  孤立行の罰と空き行の罰は、エンジンを作るときに決める `CompilePenalties`（`Engine::with_penalties`）。既定の
  組み合わせは `CompileStyle::Strict`（孤立行 3250、空き行 3000、段落末尾処理 4 字で使う）と
  `CompileStyle::Loose`（孤立行 0、空き行 150。`Engine::new` の既定）。`waritsuke-render --compile[=strict]`。

- 浮動体（JLReq §4.3）：`BlockObject::float`（`Float`、置き場所 `FloatArea`）。全面の浮動体は、参照の位置のページの
  次のページを一枚使う。横組の天地の浮動体は、今の段の地に入れば地に、入らなければ次の段・ページの天に置く
  （文書全体最適化では地か次の天かを選び、参照の見開きより後ろに置く罰 `CompilePenalties::float_away`）。回り込む
  浮動体（`Float::wrap`、`WrapSide`：横組は天地の図版を行の左右・小口・のどに寄せ、縦組の天地は常に回り込み）は、
  置いたページの行の行長を短くする。回り込む浮動体のある文書は、プレビューも行と割り付けを一緒に決める。テスト用の
  記法の `\blockobject[float=page|top|bottom|topbottom, window=…, wrap=left|right|foreedge|gutter]`。
- 浮動体の強制排出 `Block::FloatBarrier`（テスト用の記法の `\floatbarrier`）。
- 長さで指定するブロックの外部オブジェクトの行取り：`BlockObject::lines` を `BlockLines`（`Lines`・`Length`）にした
  （互換を壊す）。長さは収まる最小の行数に切り上げ、オブジェクトを行取りの中央に置く。テスト用の記法の
  `\blockobject[height=…]`。
- 分割禁止のまとまり（JLReq §4.5.3）：`Block::KeepStart`・`Block::KeepEnd`。間のブロックを段・ページで分けず、
  今の段に入らなければ次の段から置く。テスト用の記法の `\begin{keep}`・`\end{keep}`。
- 見開きの浮動体 `FloatArea::Spread`（JLReq §4.4.4）：参照の位置より後ろの最初の見開き（偶数ページから二ページ）を
  使い、二ページの版面にわたる矩形に置く。同じ図版を両方のページに置き、紙の外を `PlacedObject::clip` で断つ。
  テスト用の記法の `float=spread`。
- 浮動体の窓 `Float::window` を守る：置き待ちの天地・回り込む浮動体が窓の最後の見開きまで来たら、本文より先に段を
  進めて置く（浮動体が混み合う文書の割り付けが変わる）。
- 天地の浮動体の版面の辺からの位置 `Float::offset`（`FloatOffset`：天地の辺から・寄せた側の辺から。JLReq §4.3.5）。
  負なら版面の外（裁ち切りの側）へずらし、本文の避ける範囲もずらした分だけ変わる。テスト用の記法の
  `headoffset`・`sideoffset`。
- 位置に依存する文言（要件 §3.7.1）：`InlineKind::PlaceRef`（`PlaceRef`）。参照先が同じページの前・後ろ、同じ見開きの
  別のページ、別の見開きのどこにあるかで候補の文言を選ぶ。文言の幅が変われば組み直し、選び直すのは二度まで（定まら
  なければ診断）。アンカーの位置 `AnchorPlace` に段と版面の中の位置 `column`・`offset` を足した。テスト用の記法の
  `\placeref`。
- 文書全体最適化の段落の変種の制限 `CompilePenalties::looseness`：段落の行数を段落最適化の行数から何行まで増減して
  よいか（`Strict` は 2、`Loose` は 1）。和文の段落ごとの行数の揺れが積み重なって状態の数が行数倍になっていた
  のを抑え、段組の見本で 12 秒から 0.07 秒になった。見本と孤立行の比較の文章では、制限しないときと同じ組み方。
- 参照の費用：`InlineKind::Reference`（`Reference`）。文書全体最適化で、参照の位置と参照先（アンカー、名前の付いた
  外部オブジェクト）の見開きの差ごとの費用 `by_spread`（窓の外には置かない）と、参照先のページの偶奇の費用 `side`
  を課す。同時にぶら下がる参照の数は `CompilePenalties::dangling` まで（既定 2）。満たす組み方がなければ参照の
  費用を除いて組む。プレビューと、参照のない文書の組み方は変わらない。
- 組み直しの打ち切り方 `Relayout`（`Engine::set_relayout`）：ページ参照・位置に依存する文言の組み直しの回数の上限
  `passes`（既定 3、これまでと同じ）と、振動（決め直した文言が前に組んだ文言に戻る）したら打ち切ってその組版を
  返す `stop_on_cycle`（既定 `false`）。打ち切ったときは診断を返す。`Mode::Compile` と `Reference` の説明に、
  重いので余程こだわるのでなければ勧めない旨を書いた。
- アンカーとページ参照：`InlineKind::Anchor`、`InlineKind::PageRef`（`PageRef`：幅の決まった箱にノンブルを入れる）、
  組んだ結果の `Layout::anchors`（`AnchorPlace`）。ページ参照のある文書は二度組む。テスト用の記法の `\label`・
  `\pageref`。`PageRef::format`（`\pageref[format=第一頁]`）で番号を箇条書きの番号と同じ書式で書ける
  （`format_number`。漢数字・ローマ数字・欧字・丸数字）。
- 回り込む浮動体の横には、行長を決め直せない要素（見出し・引用・タブのある段落など）を置かず、浮動体の占める行の
  後ろから置く。
- 図版の前後に本文が数行だけ挟まるときの罰 `Rules::figure_lines`（`FigureLines`、文書全体最適化。テスト用の記法の
  `figurelines`・`figurelinespenalty`）。

### 変更（互換を壊す）

- `Heading` にフィールド `offset` を、`Subtitle` にフィールド `gap` を、`FontSet` にフィールド `links` を、`Columns` に
  フィールド `balance` を、`InlineStyle` にフィールド `side_line`・`strike` を、`DisplayItem` に `Wave` を足した。
  `Paragraph` にフィールド `tabs` を、`PlacedObject` にフィールド `clip` を、`RunRole` に `Leader` を、`InlineKind` に `Tab`・`ListLabel` を、`Mode` に `Compile` を、エンジンの設定 `CompilePenalties`・`CompileStyle` を、`BlockObject` にフィールド `float` を、`Rules` にフィールド `figure_lines` を、`Block` に `FloatBarrier` を、`InlineKind` に `Anchor`・`PageRef` を、`Layout` に `anchors` を、`LabelAlign` に `Center` を足した。

### 変更（組版の結果が変わる）

- テスト用の記法で、`face` に和文の `sans` がなく `gothic` があれば、`\textsf` の和文を `gothic` で組む（今までは主の
  フォント）。`gothic` の欧文も同じに `sans` で組む。
- 字のクラス：附属書 A がプロポーショナルの字形のまま cl-01〜cl-19 に挙げる字（° U+00B0 の cl-13）を、欧文用文字
  （cl-27）でなくそのクラスにする（「25°」の ° の前で改行しない）。
- 欧文用の括弧と約物：`)`・`]`・`}`・`,`・`.`・`;`・`:`・`!`・`?` の前と、`(`・`[`・`{` の後ろでは、和字との間でも改行しない
  （今までは「す)」の間で改行できた）。欧文用の括弧の内側（`(` の後ろ、`)` の前）の和字・和文の括弧・句読点との間には、
  和欧間の空きを入れず、行の調整でも延ばさない（pTeX の扱いにならう）。
- 改段（`PageBreak::Column`）：空の段でも次の段へ移り、続けて書けばその数だけ段を空ける（今までは空の段では何も
  しなかった）。改段のある帯は、横組でも各段の行数をそろえない（最後の段を空けられる）。

## 0.10.0（2026-12-05）

### 追加

- 外部オブジェクト（`Object`：描く側が解決する `key`、代替テキスト `alt`、名前 `name`）。core は中身の形式を知らず、
  表示リストに `DisplayItem::Object`（`PlacedObject`：`key`、矩形、重なりの深さ）を出す。
  - インライン：`InlineKind::Object`（`InlineObject`：行の方向の長さと、取る行数）。`ObjectWrap::Expand` は行送りを
    広げ、`ObjectWrap::RunAround` は段落の先頭に置いて 2 行目からの行を箱の分だけ下げる（本文を回り込ませる）。
    回り込ませる行はページで分けない。
  - ブロック：`Block::Object`（`BlockObject`：行取りの行数、長さ、そろえ）。
  - 重ねて描くもの：`Block::Overlay`（`Overlay`：ページの領域か名前の付いた外部オブジェクトの箱 `Anchor` に描く）。
    重なりの順は `Layer`（本文の上か下か `Plane`、同じ面の中の高さ `level`、名前で指定する上下 `above`・`below`）から
    ページごとに決め、矛盾があれば診断を返す。`Overlay::repeat` で後ろの全ページに描き、同じ名前の次のものか
    `Block::OverlayEnd` で終える。
  - 位置と大きさ `Overlay::place`（`Placement`）：ページの領域の辺（`Edge`・`Side`）からの距離で決める。
    `Placement::resolve` は飾りからも使える。
  - 扉の中身 `TitleItem::Object`・`TitleItem::Overlay`。飾りからは `Canvas::object` で描く。
- 差分：`Layout::diff`（`LayoutDiff`：ページ数、描き直すページ、新しいフォント、診断が変わったか）と、ページの内容の
  ハッシュ `Page::fingerprint()`（求め方を文書化した XXH3）。組版と表示が別のプロセスにある構成のため。
- 任意の `serde` feature：表示リストの型と `LayoutDiff` に `Serialize`（`FontId` は 16 進の文字列）。
- 振分け（JLReq §3.7.2）：`InlineKind::Furiwake`（`Furiwake`）。項目の数と行の数は別（項目の中で改行できる）。行は縦中横の中身と同じ要素（`TcyPart`：文字列・ルビ・添え字）の並びで、
  ルビは行の前に置く。字の大きさは長さで指定する。
  置いた行の行送りを全体が収まる行数（`Furiwake::lines` があればその行数）に広げ、本文の行はその中央に置く。
  括弧（`Bracket`：字か外部オブジェクト、`BracketKind`）は側ごとに付けるかを決め、全体の長さまで伸ばし、幅は
  比で指定する。半角の括弧は欧文のフォントで組み、縦組では回す。
- 字形の縦の倍率 `GlyphRun::y_scale`（振分けの括弧を伸ばすのに使う）。SVG と Qt の描画も対応。
- 改行しない要素：`InlineStyle::no_break`（テスト用の記法は `\mbox{…}`）。
- テスト用の記法：命令の `[…]` の `"…"` の中に `]`・`{` を書ける。
- テスト用の記法：`face` のファミリーの `rm` を主のファミリーとして読む（主のファミリーの太字・斜体を足せる）。
- 窓見出し（JLReq §4.1.10）：`HeadingForm::CutIn`。後ろの段落の先頭に本文の字の大きさの二分下げて置き、本文を
  回り込ませる。取る行数は `Heading::lines`（見出しの行が収まらなければ、行取りの始めにそろえて本文に重ねる）。見出しの行数は `Heading::cut_in_lines`（texlike の `textlines`）、
  なければ字数で決める（6 字まで 1 行、20 字まで 2 行、それより多ければ 3 行）。領域の幅は本文の字の大きさの
  整数倍、本文との間は全角。
- テスト用の記法：システムのフォントの一覧をファイルに書いて読む `SystemFonts::write_index`・`read_index`（フォントの
  フォルダ・ファイルの更新時刻が変われば読まない）と、メモリの一覧を捨てる `SystemFonts::clear`。
- `Engine::clear_caches`。エンジンは組版のたびに、使わなかったフォントも捨てる（今までは段落と行分割だけ）。
- `Settings::new(fonts, direction, page)`（既定のない値だけを受け取る）、`TcyPart::text`・`Ruby::base_text`、`Length` の
  符号の反転（`-length`）。
- ページの領域 `Region`（紙、基本版面、段、ノンブル、段の末尾の注の領域 `Notes`、並列注の領域 `Parallel`、飾りが
  `Canvas::region` で公開した領域 `Named`）と `Page::region`・`PageInfo::region`。`Anchor::Object` の名前のオブジェクトが
  なければ、その名前の公開した領域に重ねて描く。
- テスト用の記法：`\object[…]{パス}`・`\blockobject[…]{パス}`・`\overlay[…]{パス}`・`\endoverlay{名前}`。領域の名前は
  `paper`・`textblock`・`column<n>`・`folio<n>`・`notes<n>`・`headnotes`・`sidenotes`・`footnotes`、ほかは公開した領域。
- Qt：外部オブジェクトを描く（画像のパスは原稿のフォルダから）。テスト用のエディタの「領域」（Ctrl+R）でページの領域の枠と名前、外部オブジェクトの箱の枠を重ねて描く（QML の項目は `showRegions`）。`TypesetDocument::paintPage` に引数 `regions` を足した。
- SVG の出力：外部オブジェクトを `<image>` で描く。ページの領域の確認用の図 `regions_svg` と `waritsuke-render --regions`。

### 変更（互換を壊す）

- `Block` に `Overlay`・`OverlayEnd`・`Object` を、`TitleItem` に `Object`・`Overlay` を、`InlineKind` に `Object` を、
  `DisplayItem` に `Object` を足した。`Page` にフィールド `regions` を足した。
- `#[non_exhaustive]` の付け方を一つの規則にした（lib.rs の説明）。JLReq で選択肢が決まっている `Align`・`RubyOverhang`・
  `BracketOverhang`・`RubyReach`・`GroupRubySpacing`・`RubyLineEdge`・`FontShape` から外し、版が上がると増える
  `PageMode`・`Length`・`TcyPart`・`TcyFit`・`FolioPosition`・`FolioStyle` に付けた。
- `Settings::lang` と `Lang` を core から除いた（組版の規則に使わない）。テスト用の記法の `lang` は `Manuscript::lang()`
  （`waritsuke_texlike::Lang`）で読む。
- 罫の型 `Rule` を除き、`DisplayItem::Rule(Rect)` にした。
- 名前を変えた：`Scripts` → `ScriptedBase`、`Notes` → `NoteSettings`、`TitlePage::all_paragraphs` → `paragraphs`。
- `InlineStyle` にフィールド `no_break` を、`GlyphRun` にフィールド `y_scale` を、`InlineKind` に `Furiwake` を足した。
- `Page::fingerprint` をフィールドからメソッドにした（ページの中身から求める。領域も含める）。
- `PageInfo::text_block` をフィールドからメソッドにした（領域は `PageInfo::regions`）。

### 変更（組版の結果が変わる）

- 別行見出しの行取り（`Heading::lines`）は指定どおりの行数にする。これまでは見出しの行が収まるまで行取りを
  増やしていた。収まらないときは、行取りの始め（横組は上、縦組は右）にそろえて後ろに重ねる。

## 0.9.0（2026-12-05）

### 追加

- 書体（NFSS にならう）：インライン要素ごとの書体 `Inline::style`（`InlineStyle`：ファミリー、太さ `FontWeight`、
  幅 `FontWidth`、形 `FontShape`、字の大きさの比、行と直角の方向の位置 `raise`）。書体のフォントは
  `FontSet::faces`（`StyledFont`：ファミリー、書体、文字の種類 `Script`）で宣言する。
  - 頼んだ書体がなければ、同じファミリーの近いものか、主のファミリーで組み、診断を返す。
  - 字の大きさと位置を変えても行送りは変えない。隣の行に掛かれば診断を返す。TeX のロゴのように、字を上下にずらして組める。
- 添え字（§3.7.1）：上下に重ねる添え字と、親文字の前に付く添え字（`Scripts`・`ScriptColumn`）。
- 見出し：副題 `Heading::subtitle`（`Subtitle`、JLReq §4.1.6）、同行見出し `HeadingForm::RunIn`（§4.1.9）、
  見出しの中の約物の空き `HeadingPunctuation`（§4.1.2）、続けて掲げるときの行取り `Heading::lines_after_heading`
  （§4.1.6）。続けて掲げた見出しは、まとめて次の段・ページへ送る。
- テスト用の記法：`\subtitle{…}`、見出しのキー `form`・`punct`・`afterlines`・`subsize`・`subindent` と書体のキー、
  フロントマターの `heading1`〜`heading9`（階層ごとの既定）。
- テスト用の記法：添え字の `^`・`_`・`^^`・`__`（`x^1_2`、`x^1{}_2`、`^^a__bx` など）とエスケープ `\^`・`\_`。
- テスト用の記法：`\textstyle{…}{中身}` と略記 `\textbf`・`\textit`・`\textsf`・`\textgt`・`\textmc` など、`\raise{長さ}{中身}`、
  フロントマターの `face`。
- 扉（JLReq §4.1.2）：`Block::TitlePage`（`TitlePage`・`TitlePageKind`、中身は `TitleItem` の並びで、見出し・段落・空き行。
  画像は外部オブジェクトと一緒に `TitleItem` に足す）。改丁して中身を版面の中央に置き、中扉は裏を
  白ページにする。扉のページにはノンブルを置かない（`TitlePage::folio` で置く）。
- ノンブルを置かないページの指定 `Block::NoFolio`（§2.6.3）と、飾りから読む `PageInfo::folio_hidden`。
- 縦中横の中の添え字 `TcyPart::Scripted`（JLReq §3.7.1 の注）：縦組で、横組と同じに組んで縦中横にする。`Scripts::text`。
- テスト用の記法：`\tatechuyoko{…}` の中の添え字（`\tatechuyoko{H_2O}`）。
- テスト用の記法：`\begin{titlepage}[kind=…, folio=…]`・`\nofolio`、フロントマターの `align`（段落のそろえの既定）。

### 変更（互換を壊す）

- `Heading` にフィールド `subtitle`・`form`・`punctuation`・`lines_after_heading` を足した。`Mode::Preview` の
  `focus` の段落の番号は、副題も一つと数える。
- `Block` に `TitlePage`・`NoFolio` を、`TcyPart` に `Scripted` を足した。
- `InlineKind::Scripted` を `Scripted(Scripts)` にした（親文字の前・後ろの列の並び）。
- テスト用の記法：本文の `^`・`_` は添え字の記号になった。字として書くには `\^`・`\_`。
- `Inline` にフィールド `style` を足した（`Inline::new(kind, source)` は既定の書体で作る）。`FontSet` に
  フィールド `faces` を足した。

### 変更（組版の結果が変わる）

- 段落最適化の、空ける行の悪さの式を変えた。今までは段階ごとに、その段階の容量に対する使った量の比で測って
  いたので、容量の小さい段階（欧文間隔一つなど）を使い切るだけで悪さが 100 増え、行を延ばすと悪さが増える
  ことがあった（欧文間隔を含む行を避け、もっと空いた行を選ぶ）。今は、段階 k 以降に回る量を行の重みの四分で
  測って足す。行を延ばしても悪さは増えない。第 1〜3 段階の容量のない行（和文だけの行など）の悪さは変わらない。
  欧文間隔・和欧間・第 3 段階の字間を含む段落は、改行の位置が変わることがある。

## 0.8.0（2026-12-05）

### 追加

- 注（JLReq §4.2）：`InlineKind::Note`（`Note`：種類 `NoteKind` の `Footnote`・
  `Endnote`・`Sidenote`・`Headnote` と、本文の段落）と `Block::Endnotes`。設定 `Settings::notes`（`Notes`：種類ごとの
  `NoteStyle`。合印の置き方 `MarkPlacement`（行の中・行間）、番号 `NoteNumbering`（書き方 `NoteNumberStyle`・
  前後の文字列・1 に戻す単位 `NoteReset`）、注の字の大きさ・行間・後注の字下げ）。合印は合印中の文字（cl-20）
  として組み、行間の合印が行頭より前へはみ出すなら、合印の先頭を行頭に揃える（§4.2.3）。後注は `Endnotes` の位置（なければ文書の末尾）に、行長を注の字の整数倍にして行末を版面の端に
  揃えて置く。横組の脚注（§4.2.5）は、合印のある段の版面の末尾に接して、区切りの罫（表罫、行長の 1/3）の後ろに
  置き、本文との間の半端は罫の前に取る。入りきらない脚注の行は、次の段・ページの脚注の領域の先頭に回す。回るのが脚注の最後の一行だけなら、
  最後の段落を追い込んで組み直して回さず、追い込めなければ前の行も一緒に回す
  （ページなしのモードでは文書の末尾にまとめる）。縦組の傍注（§4.2.6）は、見開きの合印の注を奇数ページの
  左端（段組では最後の段）にまとめて同じ形で置き、改ページの直前と文書の末尾では、偶数ページでも本文の後ろに
  置いて空きを注の後ろに残す。並列注（§4.2.7：縦組の頭注 `NoteKind::Headnote`・脚注、横組の傍注）は、本文と
  並ぶ領域に、合印のある行の始まりに揃えて置き（重なれば後ろへずらし、領域を越えれば前へ詰め、それでも入らない
  分は次のページの領域の先頭へ）、天付き・番号の後ろ二分アキで組む。領域は `Notes::parallel`
  （`ParallelNotes`：取る場所 `ParallelArea`（版面の中で本文の行長を縮める・版面の外の余白）、横組の傍注の側
  `SidenoteSide`（小口・右）、字数、本文との空き）で、文書にその種類の注があるときだけ、文書の全体で一つ取る。
  表示リストの役割 `RunRole::NoteMark`。テスト用の記法 `\footnote`・`\endnote`・`\sidenote`・`\headnote`・
  `\endnotes` と、`footnote`・`endnote`・`sidenote`・`headnote` で始まるキー、`parallelarea`・`sidenoteside`・
  `parallelchars`・`parallelgap`。
- 設定 `Settings::focus_breaking`（`LineBreaking`）：プレビューで書いている途中の段落（`Mode::Preview` の
  `focus`）を貪欲法（既定）で組むか、段落最適化で組むか。テスト用の記法のキー `focusbreak`。

### 変更（互換を壊す）

- `Settings` に `focus_breaking`・`notes` を、`InlineKind`・`Block`・`RunRole` に注の要素を足した（構造体の式で
  組み立てる所と、網羅的な `match` は直す）。

### 文書

- 要件定義と設計の正本を GitHub の Wiki に移した（`docs/requirements.md`・`docs/design-v0.1.0.md` を削除）。

## 0.7.0（2026-12-03）

### 追加

- CI（GitHub Actions）：整形、clippy（Linux の一つの経路）、試験（Linux は Qt 6.8 と 6.10、Windows・macOS は Qt 6.10）、
  `cargo-semver-checks` による版の上げ方の検査。
- ページの左右とノンブル（JLReq §2.6）：`Page::place`（本の中の物理的な位置 `PagePlace::number` と見開きの左右
  `PageSide`）と `Page::folio`（ノンブル `Folio`。`Folio::label` で印刷する文字列：アラビア数字・漢数字の位取り・
  ローマ数字の小文字）。ノンブルはページの数とは別に数える。ページなしのモードではどちらも `None`。
- 設定 `PageMode::Paged::pagination`（`Pagination`：綴じ方 `Binding`、最初のページの位置 `first_page`、ノンブルの
  数え方 `folio`（`Numbering`：始まり・書き方・増える順か減る順か。減る順は逆ノンブル）、印刷する位置
  `folio_marks`。既定は `Pagination::for_direction`）。テスト用の記法のキー `binding`・`firstpage`・`foliostart`・
  `folio`・`folioorder`・`foliopos`・`foliosize`・`foliodistance`・`folioindent`。
- ノンブルの印刷（JLReq §2.6.1）：`FolioMark` で、天・地の小口側・中央・ノド側（隠しノンブル）に横組で、小口の
  余白に縦組で置く。版面からの空きと入り、字の大きさ、前後の文字列、別の数え方（逆ノンブルと通しノンブルを
  両方付けるとき）を指定できる。一つのページに複数置ける。既定では印刷しない。
- ページの飾り：`Engine::layout_with` に `Decorate`（`Fn(&PageInfo, &mut Canvas)` でよい）を渡すと、ページごとに
  柱・罫などを描ける。`PageInfo` はページの位置と左右、ノンブル、紙と版面の矩形（`Rect`）、柱に掲げる見出し
  （`heading(level)`・`headings_here`）を、`Canvas` は文字列を文書のフォントで一行に組んで置くこと（`typeset`・
  `put`。組方向は文書と別に選べる）と、塗りつぶした矩形（`rule`）を描くことを与える。飾りは
  `Page::decorations` に本文と分けて入る（`Page::all_items` は両方）。Qt のプレビューと SVG は飾りも描き、文字の
  選択は本文だけ。
- 改ページ・改丁（`Block::PageBreak`：`PageBreak::Page`・`Recto`・`Verso`、JLReq §4.1.4・§4.1.5）：次のブロックを
  新しいページから始め、偶奇が合わなければ白ページを入れる。直前のページの末尾は空けておく。白ページには
  組み込みのノンブルを置かない（`PageInfo::is_blank`）。テスト用の記法 `\newpage`・`\newpage[recto]`・
  `\newpage[verso]`。
- テスト用の記法のキー `revfoliopos`・`revfoliostart`：逆ノンブルをノンブルと別の位置に同時に置く。
- 段組（JLReq §2.2.4）：`PageMode::Paged::columns`（`Columns`：段数と段間）。横組は段を左から右、縦組は上から
  下に並べ、どの段も同じ行の位置を使う。改段（`PageBreak::Column`）、改ページの直前のページと最終ページで
  横組の各段の行数を揃える処理（§4.1.5）、段抜きの見出し（`Heading::span`・`HeadingSpan::All`、§4.1.11：前の
  本文を見出しの前で折り返して各段の行数を揃え、後ろに本文が入らなければ次のページへ）。テスト用の記法の
  キー `columns`・`columngap`、`\newpage[column]`、`\heading{span=all}`。
- Qt：`pageLabel`・`pageSide`（`TypesetDocument` はページの番号を取る、`TypesetView` は今のページ）。
- 別行の引用（`Block::Quote`、JLReq §4.5.3・§4.2.4）：字を小さくし行間を狭めて組み、前後の本文との間に基本版面の
  行間を取り、後ろの本文を基本版面の行の位置に戻す。版面の末尾に来た引用は末尾に接するように送る。テスト用の
  記法 `\begin{quote}[size=…, leading=…, start=…, end=…]` 〜 `\end{quote}`。
- 上書きと代替のフォント：`FontSet::overrides`・`FontSet::fallback`（`FontRule`：フォントと、使う字の範囲）。字ごとに、
  範囲に合う上書きのフォント、主のフォント（`ja`・`latin`）、範囲に合う代替のフォントの順に、字形を持つ最初の
  フォントで組む（仮名だけをかな書体にする、記号を別のフォントで補う、など）。どれにも字形がなければ今までどおり
  `MissingGlyph`。使うかもしれないフォントはすべて `Layout::fonts` に入る。`FontSet::new` を足した。
- テスト用の記法：フォントを名前でも指定できる（`jafont = "Noto Serif CJK JP" bold`。システムのフォントから
  `fontdb` で探す）。キー `override`（繰り返して書ける）・`fallback`（カンマで区切る）。字の範囲は `U+3041-309F` の形。
  `SystemFonts` で読み込む。`waritsuke-render` と Qt のプレビューも名前で引ける。

### 変更

- 版面のノドの側を、ページの番号の偶奇でなく見開きの左右から決める。縦組の偶数ページの末尾の見出し（§4.1.7）は、
  本の中の位置で偶数ページかを決める。`firstpage` が偶数なら、組版の結果が変わる（今までと同じ結果は既定の 1）。
- `PageMode::Paged` に `pagination`・`columns` を、`Page` に `decorations` を、`Heading` に `span` を足した
  （互換を壊す）。
- ページ分割を、行の枠の数でなく行送り方向の位置で行う（`page.rs`）。今までの原稿の組版の結果は変わらない。
- `FontSet` に `overrides`・`fallback` を足した（互換を壊す。`FontSet::new(ja, latin)` で今までと同じ）。
  `Manuscript::into_document` の読み込みの関数は、パスの代わりに `FontSpec`（パスか名前）を受け取り、`FontData`
  を返す（互換を壊す。`SystemFonts::load` を渡せばよい）。字形のない字の診断の文は「…のフォントと上書き・代替の
  フォントに字形がない」になる。

## 0.6.0（2026-12-03）

### 追加

- C++（Qt 6・CMake）から Qt の層を使う入口：`crates/waritsuke-qt/CMakeLists.txt`（`Waritsuke::Qt`。cxx-qt-cmake と
  Corrosion で静的ライブラリとしてビルドする）と、例 `crates/waritsuke-qt/examples/cpp`（Widgets・QML）。
  `waritsuke-qt` の `crate-type` に `staticlib` を足した。
- `waritsuke::renderPage`（`cpp/widget.h`）：ページを倍率を決めて `QImage` に描く。テスト用のエディタに、今のページを
  画像でコピーする・PNG か JPEG に書き出す操作（300 dpi）を足した。
- 表示リストの文字列：`GlyphRun::text`（並びが表す文字列）・`GlyphRun::role`（`RunRole`：本文・ルビ・圏点・行末の
  ハイフン）・`PositionedGlyph::cluster`（字形の文字列の始まり）・`GlyphRun::glyph_text`。段落の始まりと強制改行は
  `'\n'`、欧文の語の間は `' '` として次の本文の字の前に付く。
- プレビューの文字の選択とコピー：`TypesetWidget`（ドラッグ、Ctrl+C、Ctrl+A。`selectedText`・`copySelection`）、
  `TypesetDocument`（`glyphAt`・`textGlyphCount`・`selectedText`・`paintSelection`）、`TypesetView`（`selectionStart`・
  `selectionEnd`・`glyphAt`・`selectedText`・`copySelection`。QML の例は MouseArea で選ぶ）。テスト用のエディタでも
  使える。
- 空き行：`Block::BlankLines(n)`。`waritsuke-texlike` の `\blankline`・`\blankline[n]` と、段落のないところの
  `\par`（`\par\par` の二つ目など）。
- 続けたダッシュ（——・――）をつなぐ（JLReq §3.1.10）：字面の間を罫で埋める。表示リストに `DisplayItem::Rule`
  （塗りつぶした矩形）を足した。`Rules::connect_dashes = true`（フロントマターの `dashjoin = true`）のときだけ。
  SVG・Qt の描画は罫を描く。
- 別行見出し（JLReq §4.1）：`Block::Heading`（`Heading`：段落、階層、字の大きさの比、行取りの行数）。行取りの
  領域の中央に置き、収まらなければ行取りを増やす。ページの末尾に行取りが残らない・後ろに本文が入らない見出しは
  次のページへ送る（§4.1.7。縦組の偶数ページは置いておく）。選択は `Rules::heading`（`HeadingRules`：折り返した
  ときの行間 `line_gap`、`keep_at_even_page_end`）。`waritsuke-texlike` は `\heading{level=…, lines=…, size=…}`
  （階層ごとの既定は texlike.md）と、フロントマターの `headinggap`・`headingevenpageend`。
- 添え字（JLReq §3.7.1）：`InlineKind::Scripted { base, sub, sup }`。親文字群中の文字（添え字付き、cl-21）の
  一つの箱で、大きさと位置はフォントの OS/2。`waritsuke-texlike` は `\sup`・`\sub`・`\subsup`。

### 変更（互換を壊す）

- `GlyphRun` に `text`・`role` を、`PositionedGlyph` に `cluster` を足した（構造体の式で作っていれば直す）。
- `Block` を `#[non_exhaustive]` にし、`BlankLines`・`Heading` を足した。`InlineKind` に `Scripted` を、`Rules` に
  `heading` を足した。`DisplayItem` に `Rule` を足した（`match` に既定の腕が
  要る）。`Rules` に `connect_dashes` を足した。`paint::ffi::save_png` に罫の引数を足した。

### 変更（表示リストが変わる）

- 字形の並びを、箱ごとではなく、行の中で同じインライン要素・フォント・大きさ・向き・役割ごとにまとめる（並びの
  数が減る。描いた結果は変わらない）。
- 行頭・中央・行末そろえの段落の段落最適化は、費用が同じなら前の行を長くする（今までは前の行を短くする方を
  選ぶことがあった）。
- U+2014（EM DASH）を全角の字形（OpenType の `fwid`）で組む。原ノ味などでは既定の字形がプロポーショナル（送り幅
  0.89 字）だった。

### 修正

- Qt の描画：字形をヒンティングせずに描く。小さい倍率で字の線が画素に寄り、組んだ位置からずれていた（続けた
  ダッシュの段違いなど）。

## 0.5.0（2026-12-03）

### 追加

- 強制改行（`InlineKind::LineBreak`）。前の行は空けずに組む。
- `waritsuke-texlike`：`\par`（段落を終える）、`\newline`（強制改行）、`\noindent`（先頭行を字下げしない）。
- JLReq が挙げる別の方法を選ぶ設定（LIMITATIONS.md §4 の解消。記法はフロントマターのキー）：
  - ルビの掛け：`RubyRules::overhang`（`RubyOverhang`、`rubyoverhang`）、前の始め括弧類への掛け
    `RubyRules::opening_bracket`（`BracketOverhang`、`rubyopeningbracket`）。
  - 方式 (b) の熟語ルビで、熟語の中の他の親文字に 1.5 字まで掛ける：`RubyRules::jukugo_reach`（`RubyReach`、
    `jukugoreach`）。
  - グループルビの、両端を揃えて字間だけを空ける方法：`RubyRules::group`（`GroupRubySpacing`、`groupruby`）。
    短いルビの前後の空きの上限（1.5 倍）：`RubyRules::group_end_limit`（`grouprubyends`）。
  - 行頭・行末に親文字の端を揃える方法：`RubyRules::line_edge`（`RubyLineEdge`、`rubylineedge`）。
  - 割注を括弧で囲まずに決まった空きで分ける方法：`Rules::warichu_gap`（`warichugap`）。

### 変更（互換を壊す）

- `RubyRules` に `overhang`・`opening_bracket`・`jukugo_reach`・`group`・`group_end_limit`・`line_edge` を、
  `Rules` に `warichu_gap` を足した（構造体の式で作っていれば `..Default::default()` が要る）。

### 変更（組版の結果が変わる）

- 熟語ルビを熟語の中で改行したとき（方式 (b)、または肩付きの長いルビ）、分けた側の行頭・行末で、ルビを親文字の
  外へ出してよくした（JLReq の原則の、ルビの端を行頭・行末に揃える方法。以前は分けた側でルビを親文字の中に
  収め、収まらなければ親文字の字間を空けていた）。

## 0.4.0（2026-12-03）

版の番号を付けた最初の版（それまでの作業の版は `0.1.0-dev`）。v0.1.0〜v0.4.0 の範囲をまとめて含む。
版の番号は、ワークスペースの `Cargo.toml` の `[workspace.package] version` の一か所で持ち、各クレートは
`version.workspace = true` で受け継ぐ。

### 追加

- v0.4.0 の範囲：
  - 圏点（`InlineKind::Emphasis`。記法は `\kenten[記号]{…}`）。
  - 段落の設定（`Paragraph::style`、`ParagraphStyle`）：そろえ（`Align`：両端・行頭・中央・行末・均等割り）、
    字下げ・字上げ（`start_indent`・`end_indent`）、先頭行の字下げ（`first_indent`）。記法は
    `\para{align=…, start=…, end=…, first=…}`。
  - 字取り（`InlineKind::Jidori`。記法は `\jidori{長さ}{…}`）。
  - 段落末尾処理（`Rules::widow`。記法は `widow = 字数`）。
  - 欧文のハイフネーション（`Rules::hyphenate`、既定は有効。記法は `hyphenate = true|false`）。英語（米国）の
    Liang のパターンを `hyphenation` クレートで埋め込む（著作権の表示は `NOTICE`）。
- v0.1.0 の範囲：JLReq の文字クラス・空き量・禁則・行の調整（附属書 A〜E の表）、ルビ（モノ・グループ・熟語、
  掛け）、行分割（貪欲・段落最適化）、ページあり・なし、表示リスト、差分組版。
- v0.2.0 の範囲：縦中横（中のルビを含む）、ぶら下げ組。
- v0.3.0 の範囲：割注。
- `waritsuke-texlike`：テスト用の記法の解析器。
- `waritsuke-qt`：QML の項目 `TypesetView`、QPainter の描画関数、フォントの集合（`.ttc`）への対応。
- `waritsuke-svg`：確認用の SVG の出力。
- 詰める処理の方法の選択（`Rules::reduction`）、禁則の段階 1・2、等号類・演算記号の組み方、行末の中点類の
  前後の四分をまとめて詰める処理。
- ルビ：肩付き（`RubyRules::position` と、ルビごとの `Ruby::position`）、片仮名に掛けるかの選択
  （`RubyRules::overhang_katakana`）、熟語ルビの JLReq 附属書 F の方式（`JukugoMethod::Jlreq`）。
  テスト用の記法では `rubyposition`・`rubyonkatakana`・`jukugo` と `\ruby[kata]{…}{…}`。
- 縦中横を一字分に縮める設定（`Rules::tatechuyoko`、`TcyFit`）。表示リストの `GlyphRun::x_scale`。
- Qt の層：Widgets の項目（`TypesetDocument` と `waritsuke::TypesetWidget`）、原稿の文字列（`text`）と
  変更をまとめる待ち時間（`debounceMs`）、倍率の切り替え（`scaleMode`・`zoom`）、テスト用のエディタ
  （`examples/editor.rs`）。

### 変更（互換を壊す）

- `Paragraph` に `style: ParagraphStyle` を、`InlineKind` に `Emphasis`・`Jidori` を、`Rules` に `widow`・
  `hyphenate` を足した（`Paragraph` は `..Paragraph::default()` で作れる。`Align` は `#[non_exhaustive]`）。
- `Ruby` を構造体（`kind: RubyKind` と `position`）にした。以前の `Ruby` の列挙は `RubyKind`。
- `Rules` に `ruby`・`tatechuyoko` を、`GlyphRun` に `x_scale` を足した。
- Qt の層：QML のプロパティの名前を camelCase にした（`pageCount`・`focusBlock` など。以前は snake_case で
  出ていて、`main.qml` の `pageCount` は効いていなかった）。

### 変更（組版の結果が変わる）

- 欧文の長い語を、ハイフンを付けて語の中で改行する（既定。`hyphenate = false` で以前と同じ）。
- 段落最適化の費用に、ハイフンで終わる行の罰、ハイフンで終わる行の連続の罰、最後から二行目がハイフンで終わる
  罰を足した（ハイフンのない段落の結果は変わらない）。
- 同じ種類の分離禁止文字の並び（——、……）の間で改行しなくなった。
- `ex` が欧文のフォントの x の高さになった（以前は欧文の字の大きさの半分）。
- 熟語ルビ（ルビが親文字より長い字があるもの）を、熟語の中の親文字の間で改行できるようにした。分けた部分は
  それぞれ組み直す（二字に分ければ、それぞれモノルビ）。
- 平仮名一字を挟む二つのルビ：前のルビはルビ一字分まで掛け、後ろのルビは前から掛かった量を引いた分まで掛ける
  （以前は両方を半分にしていた）。
- 前の終わり括弧類の後ろの二分、後ろの始め括弧類の前の二分にもルビを掛ける（以前は掛けなかった）。その二分を
  行の調整で詰めたら、掛けの量も詰めた後の空きまでにする。中点類は、四分の空きに掛けた残りを字面に掛ける。
- 縦中横の中身が一字分より広ければ、横に縮めて一字分に収める（既定。`tatechuyoko = overflow` で以前と同じ）。
- 縦中横の一部に付くルビを、その部分の上に横書きで置く（以前は縦中横の右に、全体の中央に置いていた）。
- 割注のすぐ前・後ろの括弧を、割注始め・終わり括弧類（cl-28・cl-29、全角の箱、前・後ろの字とベタ）として組む。
- 割注の二行の分け方：分けてよい位置（本文と同じ禁則）のうち、二行目が一行目より長くならない、半分に最も
  近い所で分ける。割注の幅は一行目の長さ（以前は字の数で半分に分け、字の数が奇数なら一行目を詰めていた）。
- 割注の中の約物を半角の箱にする（以前は全角の箱に表1 の空きを足していた）。割注の中の欧文を欧文のフォントで
  組む。
- 親文字が一字のグループルビ（`\ruby{頁}{ぺえじ}`）をモノルビと同じに組む（隣の字に掛けるようになった）。
