"""抽出したセルと背景色から、リポジトリに置く表のデータ（TSV）を作る。"""
import json, re, sys
OUT = sys.argv[1]
HEADER = ("# 出典：W3C「日本語組版処理の要件（日本語版）」Working Group Note 2020-08-11\n"
          "# https://www.w3.org/TR/2020/NOTE-jlreq-20200811/ （{what}）\n"
          "# Copyright © 2008-2020 W3C® (MIT, ERCIM, Keio, Beihang). 表の PDF から機械的に抽出し、セルにまたがった語だけを手で直した。\n")
FIX = {
    't2': {('cl-05','cl-05'): '注 3）', ('cl-05','cl-06'): '1/4 be',
           ('cl-10','cl-23'): '注 7）', ('cl-10','cl-24'): '1/4 be',
           ('cl-11','cl-23'): '注 7）', ('cl-11','cl-24'): '1/4 be',
           ('cl-16','cl-23'): '注 7）', ('cl-16','cl-24'): '1/4 be',
           ('cl-23','cl-23'): '注 11）', ('cl-23','cl-24'): '1/4 be hang',
           ('cl-28','cl-09'): '注 14）', ('cl-28','cl-10'): '注 15）', ('cl-28','cl-11'): '注 16）',
           ('head','cl-09'): '注 14）', ('head','cl-10'): '注 15）', ('head','cl-11'): '注 16）'},
    't7': {('cl-27','cl-27'): '注 11）', ('cl-27','cl-28'): '1/4-1/2'},
}
REDUCE_STAGE = {'f8b0dc': 2, 'b0e4f8': 3, '646060': 4, '9c9898': 5, 'e8e8e8': 6}
EXPAND_STAGE = {'f8b0dc': 2, 'b0e4f8': 3, 'e8e8e8': 4}
def load(n):
    cells = {}
    for l in open(f't{n}.tsv', encoding='utf-8'):
        r, c, v = l.rstrip('\n').split('\t'); cells[(r, c)] = v
    cells.update(FIX.get(f't{n}', {}))
    meta = open(f't{n}.meta').read().split('\n')
    cols = [x.split('@')[0] for x in meta[0].split()[1:]]
    rows = [x.split('@')[0] for x in meta[1].split()[1:]]
    return cells, rows, cols
def colors(n):
    d = {}
    for l in open(f'c{n}.tsv'):
        r, c, v = l.rstrip('\n').split('\t'); d[(r, c)] = v
    return d
def write(name, what, n, stage_map=None):
    cells, rows, cols = load(n)
    col = colors(n) if stage_map else None
    with open(f'{OUT}/{name}', 'w', encoding='utf-8') as f:
        f.write(HEADER.format(what=what))
        f.write('# before\tafter\tvalue' + ('\tstage' if stage_map else '') + '\n')
        for r in rows:
            for c in cols:
                v = cells.get((r, c), '')
                line = f'{r}\t{c}\t{v}'
                if stage_map:
                    k = col.get((r, c), '-')
                    if k != '-' and k not in stage_map: raise SystemExit(f'unknown color {k} at {r},{c}')
                    line += '\t' + (str(stage_map[k]) if k != '-' else '')
                f.write(line + '\n')
write('spacing.tsv', '附属書 B 表1 文字間の空き量。行 head は行頭、列 end は行末', 2)
write('linebreak.tsv', '附属書 C 表2 文字間での分割の可否。空欄は分割可', 3)
write('reduce-jlreq.tsv', '附属書 D 表3 行の調整処理で詰める処理が可能な箇所。stage は優先順位の段階（第1段階は欧文間隔）', 4, REDUCE_STAGE)
write('reduce-jis.tsv', '附属書 D 表4 同（JIS X 4051 の規定に従った例）', 5, REDUCE_STAGE)
write('reduce-books.tsv', '附属書 D 表5 同（書籍などで行われている例）', 6, REDUCE_STAGE)
write('expand.tsv', '附属書 E 表6 行の調整処理で空ける処理が可能な箇所。stage 4 は「以上で調整できない場合に均等に空ける」', 7, EXPAND_STAGE)
# 文字クラスの一覧
s = json.load(open('sections.json'))
with open(f'{OUT}/classes.tsv', 'w', encoding='utf-8') as f:
    f.write(HEADER.format(what='附属書 A 文字クラス。code は UCS の符号位置（列は空白で区切った列）。cl-19 は CJK 統合漢字のほかの字だけを挙げる'))
    f.write('# class\tcode\tremark\n')
    for i in range(1, 31):
        k = f'cl-{i:02d}'
        for l in s[k].split('\n'):
            if not l.startswith('|'): continue
            r = l[1:].split('\t')
            if r[1] == 'UCS': continue
            code = ' '.join(re.findall(r'[0-9A-F]{4,5}', r[1]))
            f.write(f'{k}\t{code}\t{r[4] if len(r) > 4 else ""}\n')
print('ok')
