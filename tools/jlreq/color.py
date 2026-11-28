"""表の各セルの背景色を、描画した画像（PPM）から読む。使い方: color.py <bbox.html> <img.ppm> <dpi>
セルの中心の付近の画素のうち、白・黒（文字）でない最頻の色を出す。白なら '-'。"""
import sys, re, collections
src = open(sys.argv[1], encoding='utf-8').read(); dpi = float(sys.argv[3])
data = open(sys.argv[2], 'rb').read()
m = re.match(rb'P6\s+(\d+)\s+(\d+)\s+(\d+)\s', data); W, H = int(m[1]), int(m[2]); px = data[m.end():]
def pix(x, y):
    i = (int(y) * W + int(x)) * 3; return tuple(px[i:i+3])
words = [(float(a), float(b), float(c), float(d), t) for a, b, c, d, t in re.findall(r'<word xMin="([\d.]+)" yMin="([\d.]+)" xMax="([\d.]+)" yMax="([\d.]+)">([^<]*)</word>', src)]
heads = [w for w in words if re.fullmatch(r'cl-\d\d', w[4])]
top_y = min(w[1] for w in heads)
cols = sorted([((w[0]+w[2])/2, w[4]) for w in heads if abs(w[1]-top_y) < 8 and w[0] > 130])
le = [w for w in words if w[4] == 'line' and w[1] < top_y + 5 and w[0] > cols[-1][0]]
if le: cols.append(((le[0][0]+le[0][2])/2, 'end'))
rows = sorted([((w[1]+w[3])/2, w[4]) for w in heads if w[1] > top_y + 5 and w[0] < cols[0][0] - 20])
lh = [w for w in words if w[4] == 'line' and w[1] > top_y + 5 and w[0] < cols[0][0] - 20]
if lh: rows.append(((lh[0][1]+lh[0][3])/2, 'head'))
s = dpi / 72
for ry, rn in rows:
    for cx, cn in cols:
        cnt = collections.Counter()
        for dx in range(-6, 7):
            for dy in range(-2, 3):
                p = pix((cx + dx) * s, (ry + dy) * s)
                if max(p) - min(p) < 8 and (min(p) > 235 or max(p) < 50): continue  # 白・黒
                cnt[tuple(v // 4 * 4 for v in p)] += 1
        c = cnt.most_common(1)[0][0] if cnt and cnt.most_common(1)[0][1] > 8 else None
        print(f'{rn}\t{cn}\t' + ('-' if c is None else '%02x%02x%02x' % c))
