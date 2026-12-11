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
  `/ActualText` にするので、縦組の字形も論理順で取り出せる。
- フォントのファイルの場所は `Resources::font_path` が決める（XDV に入るパスは 255 バイトまで）。`Files` は
  フォントのバイト列を中身のハッシュの名前で書き出す。
- 罫は DVI の `put_rule`、線分・波線は `pdf:content`、外部オブジェクトは `pdf:image`、色は `color push`、紙の
  大きさは `pdf:pagesize`、リンクは `pdf:ann` で書く。
- 不透明度・字の輪郭の線・外部オブジェクトの切り抜きは書かず、`Warning` で知らせる。
