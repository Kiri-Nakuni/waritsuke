# JLReq の表の抽出

`crates/waritsuke-core/data/jlreq/*.tsv` を作った手順。出典は W3C の JLReq（2020-08-11 の Note）の HTML と、
附属書 B〜E の表の PDF（`tables/table_ja2.pdf`〜`table_ja7.pdf`）。poppler-utils（`pdftotext`、`pdftoppm`）が要る。

```bash
# 作業用のフォルダで
python3 -I dump.py jlreq-20200811.html sections.json          # 本文を節ごとに（附属書 A の一覧を含む）
for n in 2 3 4 5 6 7; do
  pdftotext -bbox tables/table_ja$n.pdf t$n.html             # 語の位置
  python3 -I grid.py t$n.html > t$n.tsv 2> t$n.meta           # セルの表
done
for n in 4 5 6 7; do
  pdftoppm -r 200 tables/table_ja$n.pdf c$n                   # 画像にする
  python3 -I color.py t$n.html c$n-1.ppm 200 > c$n.tsv        # セルの背景色（優先順位の段階）
done
python3 -I build.py <出力先>                                  # TSV を作る（手での修正は build.py の FIX）
```
