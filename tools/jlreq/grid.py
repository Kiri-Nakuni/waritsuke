"""JLReq の附属書の表（PDF）を、語の位置からセルの表にする。
使い方: grid.py <bbox.html> → 標準出力に「行\t列\t中身」の行。"""
import sys, re, html
words = []
for m in re.finditer(r'<word xMin="([\d.]+)" yMin="([\d.]+)" xMax="([\d.]+)" yMax="([\d.]+)">([^<]*)</word>', open(sys.argv[1], encoding='utf-8').read()):
    x0, y0, x1, y1 = map(float, m.groups()[:4]); words.append((x0, y0, x1, y1, html.unescape(m.group(5))))
# 列の見出し：最も上にある "cl-NN" の並び（y が同じもの）と "line"/"end"
heads = [w for w in words if re.fullmatch(r'cl-\d\d', w[4])]
top_y = min(w[1] for w in heads)
cols = sorted([( (w[0]+w[2])/2, w[4]) for w in heads if abs(w[1]-top_y) < 8 and w[0] > 130])
le = [w for w in words if w[4] == 'line' and w[1] < top_y + 5 and w[0] > cols[-1][0]]
if le: cols.append(((le[0][0]+le[0][2])/2, 'end'))
# 行の見出し：左端の "cl-NN"（列の見出しより下）と "line head"
rowlab = sorted([(w[1], w[4]) for w in heads if w[1] > top_y + 5 and w[0] < cols[0][0] - 20])
lh = [w for w in words if w[4] == 'line' and w[1] > top_y + 5 and w[0] < cols[0][0] - 20]
if lh: rowlab.append((lh[0][1], 'head'))
rowlab.sort()
col_x = [c[0] for c in cols]
half = (col_x[1] - col_x[0]) / 2
label_right = cols[0][0] - half
cells = {}
for x0, y0, x1, y1, t in words:
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    if cx < label_right or y0 < top_y + 5: continue
    # 行：見出しの上端 - 3 以上で最も近い下側
    r = None
    for i, (ry, name) in enumerate(rowlab):
        nxt = rowlab[i + 1][0] if i + 1 < len(rowlab) else ry + 20
        if ry - 4 <= cy < nxt - 4: r = name
    if r is None: continue
    c = min(range(len(cols)), key=lambda i: abs(cols[i][0] - cx))
    if abs(cols[c][0] - cx) > half * 1.2: continue
    cells.setdefault((r, cols[c][1]), []).append((y0, x0, t))
for (r, c), ws in sorted(cells.items()):
    ws.sort(); txt = ' '.join(t for _, _, t in ws)
    print(f'{r}\t{c}\t{txt}')
print('#COLS', ' '.join(f'{n}@{x:.1f}' for x, n in cols), file=sys.stderr)
print('#ROWS', ' '.join(f'{n}@{y:.1f}' for y, n in rowlab), file=sys.stderr)
