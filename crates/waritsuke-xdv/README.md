# waritsuke-xdv

Waritsuke の表示リスト（`Layout`）を XeTeX の XDV（ID 7）に書く。XDV は TeX Live の `xdvipdfmx` で PDF になる。

```rust
let mut files = waritsuke_xdv::Files::new("out/fonts", "原稿のフォルダ");
let xdv = waritsuke_xdv::write(&layout, &mut files)?;
for w in &xdv.warnings {
    eprintln!("{w}");
}
std::fs::write("out/doc.xdv", &xdv.bytes)?;
```

```bash
xdvipdfmx -o out/doc.pdf out/doc.xdv
```

- 字形は XDV のファイルのフォントの定義と、文字列付きの字形の並びで書く。xdvipdfmx は文字列を PDF の
  `/ActualText` にする。
- 縦組の和文は、縦書きのフォント（Identity-V）で書く。縦組のページには、文字列を読む順に並べた見えない行も置く。
  Okular など poppler のソフトは、これがないと縦組の行をまたいで読む。代わりに、poppler のソフトでは選択と検索の
  印が字の上に出ない。要らなければ `Options::poppler_text` を `false` にする。
- PDF の開き方は `write_with` に渡す `Options` で指定する（`direction`・`page_layout`・`page_mode`・`open`）。右綴じの
  本なら次のように書く。PDFium（Chrome など）は、送る方向を右から左にすると文字列も右から左の言語とみなし、
  コピーした文の句読点の前後が入れ替わる。

  ```rust
  let mut options = waritsuke_xdv::Options::default();
  options.direction = Some(waritsuke_xdv::PageDirection::RightToLeft);
  options.page_layout = Some(waritsuke_xdv::PageLayout::Spread { cover: true });
  let xdv = waritsuke_xdv::write_with(&layout, &mut files, &options)?;
  ```
- フォントのファイルの場所は `Resources::font_path` が決める（XDV に入るパスは 255 バイトまで）。`Files` は
  フォントのバイト列を中身のハッシュの名前で書き出す。
- 罫は DVI の `put_rule`、線分・波線は `pdf:content`、外部オブジェクトは `pdf:image`、色は `color push`、紙の
  大きさは `pdf:pagesize`、リンクは `pdf:ann` で書く。
- 不透明度・字の輪郭の線・外部オブジェクトの切り抜きは書かず、`Warning` で知らせる。
