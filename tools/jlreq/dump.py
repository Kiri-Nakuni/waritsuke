"""JLReq の HTML を、見出しの id で区切った節ごとのテキストにする。表は行ごとに TSV にする。
英語と日本語の両方がある要素（lang 属性）は、日本語だけを残す。"""
import sys, html.parser, re, json

class P(html.parser.HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out = []          # (kind, value)
        self.skip = 0          # lang="en" の入れ子の深さ
        self.stack = []
        self.cell = None
        self.row = None
    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag in ('br','img','meta','link','hr','input','col','wbr'):
            if tag == 'br': self.text('\n')
            return
        en = a.get('lang') == 'en' and tag not in ('html','body')
        self.stack.append((tag, en))
        if en: self.skip += 1
        if self.skip: return
        if re.fullmatch(r'h[1-6]', tag) and 'id' in a:
            self.out.append(('H', a['id']))
        if tag == 'tr': self.row = []
        if tag in ('td','th'): self.cell = []
        if tag in ('p','div','li','dt','dd','h1','h2','h3','h4','h5','h6','table','figcaption'): self.text('\n')
    def handle_endtag(self, tag):
        while self.stack:
            t, en = self.stack.pop()
            if en: self.skip -= 1
            if t == tag: break
        if self.skip: return
        if tag in ('td','th') and self.cell is not None and self.row is not None:
            self.row.append(re.sub(r'\s+',' ',''.join(self.cell)).strip()); self.cell = None
        if tag == 'tr' and self.row is not None:
            self.out.append(('T', '\t'.join(self.row))); self.row = None
    def text(self, s):
        if self.cell is not None: self.cell.append(s)
        else: self.out.append(('X', s))
    def handle_data(self, d):
        if not self.skip: self.text(d)

src, outp = sys.argv[1], sys.argv[2]
p = P(); p.feed(open(src, encoding='utf-8').read())
sections = {}; cur = '_'; buf = []
for k, v in p.out:
    if k == 'H':
        sections[cur] = ''.join(buf); cur = v; buf = []
    elif k == 'T': buf.append('\n|' + v)
    else: buf.append(v)
sections[cur] = ''.join(buf)
for k in sections: sections[k] = re.sub(r'\n\s*\n+', '\n', sections[k])
json.dump(sections, open(outp,'w',encoding='utf-8'), ensure_ascii=False, indent=0)
print(len(sections))
