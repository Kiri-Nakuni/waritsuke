# 変更の記録

版の付け方は [docs/requirements.md §4.1](docs/requirements.md)：0.x の間は、互換を壊す変更で 0.y の y を、
それ以外で z を上げる。組版の結果が変わる変更は必ずここに書く。

## 未公開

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
