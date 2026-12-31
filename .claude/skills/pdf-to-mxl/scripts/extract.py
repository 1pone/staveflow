#!/usr/bin/env python3
"""从记谱软件导出的矢量 PDF 里读出钢琴谱，写成谱文。

    uv run --no-project --with pymupdf --with fonttools python -I extract.py 乐谱.pdf 输出目录
    uv run --no-project --with pymupdf --with fonttools python -I extract.py 乐谱.pdf 输出目录 --staves 2,3
    uv run --no-project --with pymupdf --with fonttools python -I extract.py --probe 乐谱.pdf

每行谱超过两个谱表时（带人声的弹唱谱、四手联弹），默认转换最上面两个；--staves 指定要哪两个，从上往下从 1 数。

只适用于「数字版」PDF：音符是嵌入的 SMuFL 乐谱字体字形（MuseScore 的 Leland、Bravura 等），
谱线、符干、符杠是矢量线条。--probe 只判断这份 PDF 属于哪一种，不做转换。

输出目录里会有 score.txt（谱文）和 layout.json（每个小节在页面上的位置，给 crop.py 用）。
拿不准的地方会写成谱文里的注释，并在最后汇总；这些小节要对着谱面核对。
反复记号（|: :|）和 segno、coda 记号会转换；房子（1. 2.）和 D.C. / D.S. / Fine / To Coda 这些文字只提示、不转换，
要对着谱面手工写进谱文。
"""
import collections
import io
import itertools
import json
import math
import pathlib
import re
import sys
from dataclasses import dataclass, field
from fractions import Fraction as F

import pymupdf

sys.dont_write_bytecode = True  # 不在脚本目录里留 __pycache__
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import stf

# ---------------------------------------------------------------- SMuFL 码位

HEAD = {0xE0A2: 1, 0xE0A3: 2, 0xE0A4: 4}
FLAG = {0xE240: 8, 0xE241: 8, 0xE242: 16, 0xE243: 16, 0xE244: 32, 0xE245: 32, 0xE246: 64, 0xE247: 64}
REST = {0xE4E3: 1, 0xE4E4: 2, 0xE4E5: 4, 0xE4E6: 8, 0xE4E7: 16, 0xE4E8: 32, 0xE4E9: 64}
ACC = {0xE260: -1, 0xE261: 0, 0xE262: 1, 0xE263: 2, 0xE264: -2}
DOT = 0xE1E7
# 谱号：字形原点所在那条线的音名，以及这个音的自然音级（C0 = 0，每个八度 7 级）
CLEF = {0xE050: ('G', 32), 0xE051: ('G', 18), 0xE052: ('G', 25), 0xE053: ('G', 39), 0xE054: ('G', 46),
        0xE062: ('F', 24), 0xE063: ('F', 10), 0xE064: ('F', 17), 0xE065: ('F', 31), 0xE066: ('F', 38),
        0xE05C: ('C', 28), 0xE07A: ('G', 32), 0xE07B: ('C', 28), 0xE07C: ('F', 24)}
DYN = {0xE520: 'p', 0xE521: 'm', 0xE522: 'f', 0xE523: 'r', 0xE524: 's', 0xE525: 'z',
       0xE529: 'pppp', 0xE52A: 'ppp', 0xE52B: 'pp', 0xE52C: 'mp', 0xE52D: 'mf', 0xE52F: 'ff', 0xE530: 'fff',
       0xE531: 'ffff', 0xE534: 'fp', 0xE535: 'fz', 0xE536: 'sf', 0xE537: 'sfp', 0xE539: 'sfz', 0xE53C: 'rf',
       0xE53D: 'rfz'}
PED, PED_UP = 0xE650, 0xE655
OTTAVA = {0xE510: (8, 0), 0xE511: (8, 1), 0xE512: (8, -1), 0xE513: (8, -1), 0xE514: (15, 0), 0xE515: (15, 1),
          0xE516: (15, -1)}
REPEAT_DOT = (0xE043, 0xE044)
SEGNO, CODA = 0xE047, 0xE048
# 认得但用不上的：花括号、演奏记号、延长记号、换气、装饰音、琶音波浪线
IGNORED = [(0xE000, 0xE00F), (0xE4A0, 0xE4DF), (0xE560, 0xE5EF), (0xEAA0, 0xEAFF), (0xE260 + 10, 0xE26F)]
# 速度记号里的小音符：一拍是几个四分音符
MET = {0xECA2: F(4), 0xECA3: F(2), 0xECA4: F(2), 0xECA5: F(1), 0xECA6: F(1), 0xECA7: F(1, 2), 0xECA8: F(1, 2),
       0xECA9: F(1, 4), 0xECAA: F(1, 4)}
MET_DOT = 0xECB7
TEMPO_WORDS = {'grave': 40, 'largo': 50, 'lento': 54, 'larghetto': 60, 'adagio': 66, 'andante': 76,
               'andantino': 84, 'moderato': 100, 'allegretto': 112, 'allegro': 132, 'vivace': 156, 'presto': 176}


@dataclass
class Glyph:
    cp: int
    x: float
    y: float
    x1: float
    size: float
    used: bool = False


@dataclass
class Seg:
    x0: float
    y0: float
    x1: float
    y1: float
    w: float
    dashed: bool = False
    used: bool = False

    @property
    def length(self):
        return math.hypot(self.x1 - self.x0, self.y1 - self.y0)


@dataclass
class Text:
    s: str
    x: float
    y: float
    x1: float
    size: float
    font: str


@dataclass
class Staff:
    page: int
    top: float
    sp: float  # 相邻两条线的距离
    x0: float
    x1: float
    index: int = 0
    system: object = None

    @property
    def bottom(self):
        return self.top + 4 * self.sp

    def pos(self, y):
        """从最上面一条线往下数的半格数。"""
        return (y - self.top) / (self.sp / 2)


@dataclass
class System:
    page: int
    staves: list
    bounds: list = field(default_factory=list)  # 小节的左右边界
    y0: float = 0.0
    y1: float = 0.0
    first: int = 0  # 第一个小节在全曲里的序号
    heavy_end: bool = False
    bars: list = field(default_factory=list)  # 所有小节线的位置，包括行首行尾不算小节边界的

    @property
    def sp(self):
        return self.staves[0].sp

    def measure_at(self, x):
        for i in range(len(self.bounds) - 1):
            if x < self.bounds[i + 1]:
                return i
        return len(self.bounds) - 2


@dataclass
class Head:
    g: Glyph
    staff: Staff
    pos: int
    base: int
    small: bool
    stem: object = None
    dots: list = field(default_factory=list)
    acc: int = None  # 自己带的临时记号
    diat: int = 0
    alter: int = 0
    tie: bool = False
    ev: object = None


@dataclass
class Stem:
    seg: Seg
    heads: list = field(default_factory=list)
    up: bool = True
    tip: float = 0.0
    beams: list = field(default_factory=list)
    flag: int = 0

    @property
    def x(self):
        return self.seg.x0


@dataclass
class Ev:
    """一个和弦或一个休止符。"""
    kind: str
    x: float
    staff: Staff
    base: int
    heads: list = field(default_factory=list)
    dots: int = 0
    up: bool = None
    grace: bool = False
    y: float = 0.0
    stem: Stem = None
    tuplet: tuple = None
    measure: int = 0  # 在所属系统里的第几个小节
    voice: int = 1
    onset: F = None
    graces: list = field(default_factory=list)
    whole_measure: bool = False

    def dur(self, length):
        if self.kind == 'rest' and self.base == 1 and (self.whole_measure or length < 4):
            return length
        return stf.note_value(self.base, self.dots, self.tuplet)


# ---------------------------------------------------------------- 读 PDF

def glyph_tables(doc, page):
    """字体名 → {字形序号: 真实码位}。

    PDF 自带的 ToUnicode 不可靠：mp、mf 这类合字会被映射成别的码位，字体里的字形名（uniE52D）才是准的。
    """
    from fontTools.cffLib import CFFFontSet
    from fontTools.ttLib import TTFont
    out = {}
    for f in page.get_fonts(full=True):
        short = f[3].split('+')[-1]
        order = []
        try:
            _, ext, _, buf = doc.extract_font(f[0])
            if ext == 'cff':
                cff = CFFFontSet()
                cff.decompile(io.BytesIO(buf), None)
                order = list(cff[0].charset)
            elif ext in ('ttf', 'otf'):
                order = TTFont(io.BytesIO(buf), lazy=True).getGlyphOrder()
        except Exception:
            order = []
        table = {}
        for gid, name in enumerate(order):
            m = re.fullmatch(r'uni([0-9A-Fa-f]{4})', name) or re.fullmatch(r'u([0-9A-Fa-f]{4,6})', name)
            if m:
                table[gid] = int(m.group(1), 16)
        out[short] = None if short in out else table
    return out


def is_music(cp):
    return 0xE000 <= cp <= 0xF8FF or 0x1D100 <= cp <= 0x1D1FF


def load(doc, page):
    tables = glyph_tables(doc, page)
    glyphs, texts = [], []
    for span in page.get_texttrace():
        table = tables.get(span['font']) or {}
        for ucs, gid, org, bbox in span['chars']:
            cp = table.get(gid, ucs)
            if is_music(cp):
                glyphs.append(Glyph(cp, org[0], org[1], bbox[2], span['size']))
    for block in page.get_text('rawdict')['blocks']:
        for line in block.get('lines', []):
            for span in line['spans']:
                run = None
                for ch in span['chars']:
                    c, (ox, oy), x1 = ch['c'], ch['origin'], ch['bbox'][2]
                    if is_music(ord(c)) or ord(c) < 32 or c == '\ufffd':
                        run = None
                    elif run is not None and abs(oy - run.y) < 0.5 and ox - run.x1 < span['size']:
                        run.s += c
                        run.x1 = x1
                    else:
                        run = Text(c, ox, oy, x1, span['size'], span['font'])
                        texts.append(run)
    thin = page.rect.width * 0.0016
    segs, polys, curves = [], [], []
    for d in page.get_drawings():
        items = d['items']
        kinds = {i[0] for i in items}
        dashed = bool(re.search(r'\d', (d.get('dashes') or '').split(']')[0]))
        if 'c' in kinds:
            pts = [(p.x, p.y) for i in items if i[0] == 'c' for p in i[1:]]
            first = next(i for i in items if i[0] == 'c')
            curves.append({'a': (first[1].x, first[1].y), 'b': (first[4].x, first[4].y), 'pts': pts})
        elif d['type'] == 's' and kinds == {'l'}:
            for _, p, q in items:
                segs.append(Seg(p.x, p.y, q.x, q.y, d.get('width') or 1.0, dashed))
        elif 'f' in d['type']:
            pts = []
            for i in items:
                if i[0] == 'l':
                    pts += [(i[1].x, i[1].y), (i[2].x, i[2].y)]
                elif i[0] == 're':
                    r = i[1]
                    pts += [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)]
                elif i[0] == 'qu':
                    pts += [(p.x, p.y) for p in (i[1].ul, i[1].ur, i[1].lr, i[1].ll)]
            uniq = []
            for p in pts:
                if not any(abs(p[0] - q[0]) < 0.01 and abs(p[1] - q[1]) < 0.01 for q in uniq):
                    uniq.append(p)
            if len(uniq) != 4:
                continue
            xs, ys = sorted(p[0] for p in uniq), sorted(p[1] for p in uniq)
            w, h = xs[-1] - xs[0], ys[-1] - ys[0]
            box = xs[1] - xs[0] < 0.01 and xs[3] - xs[2] < 0.01 and ys[1] - ys[0] < 0.01 and ys[3] - ys[2] < 0.01
            # 有的软件把线条画成细长的实心矩形
            if box and min(w, h) < thin and max(w, h) > 4 * min(w, h):
                if w > h:
                    segs.append(Seg(xs[0], (ys[0] + ys[3]) / 2, xs[3], (ys[0] + ys[3]) / 2, h))
                else:
                    segs.append(Seg((xs[0] + xs[3]) / 2, ys[0], (xs[0] + xs[3]) / 2, ys[3], w))
            else:
                polys.append(uniq)
    for s in segs:
        if (s.x0, s.y0) > (s.x1, s.y1) and (abs(s.y1 - s.y0) < 0.05 or abs(s.x1 - s.x0) < 0.05):
            s.x0, s.y0, s.x1, s.y1 = s.x1, s.y1, s.x0, s.y0
        if abs(s.x1 - s.x0) < 0.05 and s.y0 > s.y1:
            s.y0, s.y1 = s.y1, s.y0
    return glyphs, texts, segs, polys, curves


def horizontal(s):
    return abs(s.y1 - s.y0) < 0.05 and s.x1 - s.x0 > 0.5


def vertical(s):
    return abs(s.x1 - s.x0) < 0.05 and s.y1 - s.y0 > 0.5


# ---------------------------------------------------------------- 谱表、系统、小节

def find_staves(segs, page_no, width):
    rows = collections.defaultdict(list)
    for s in segs:
        if horizontal(s) and not s.dashed:
            rows[round(s.y0 * 2) / 2].append(s)
    long = []
    for y, ss in sorted(rows.items()):
        ss.sort(key=lambda s: s.x0)
        total, x0, x1 = 0.0, ss[0].x0, ss[0].x0
        for s in ss:
            total += max(0.0, s.x1 - max(s.x0, x1))
            x1 = max(x1, s.x1)
        if total > 0.2 * width:
            long.append((sum(s.y0 for s in ss) / len(ss), x0, x1, ss))
    staves, i = [], 0
    while i + 4 < len(long):
        five = long[i:i + 5]
        gaps = [five[k + 1][0] - five[k][0] for k in range(4)]
        same = max(gaps) - min(gaps) < 0.06 * gaps[0] and gaps[0] > 1
        wide = max(abs(r[1] - five[0][1]) for r in five) < 0.02 * width
        if same and wide:
            for r in five:
                for s in r[3]:
                    s.used = True
            staves.append(Staff(page_no, five[0][0], sum(gaps) / 4, min(r[1] for r in five), max(r[2] for r in five)))
            i += 5
        else:
            i += 1
    return staves


def find_systems(staves, segs, glyphs, height):
    """小节线把谱表连成系统，并给出每个系统里小节的边界。"""
    cands = []  # (x, 线段, 盖住的谱表, 碰到的最后一个谱表)
    for s in segs:
        if not vertical(s) or s.dashed:
            continue
        top = [k for k, st in enumerate(staves) if abs(s.y0 - st.top) < 0.15 * st.sp
               and st.x0 - st.sp < s.x0 < st.x1 + st.sp]
        end = [k for k, st in enumerate(staves) if min(abs(s.y1 - st.bottom), abs(s.y1 - st.top)) < 0.15 * st.sp
               and st.x0 - st.sp < s.x0 < st.x1 + st.sp]
        if top and end and end[-1] >= top[0]:
            # 只碰到下一个谱表的顶线、没有穿过它的，不算盖住了那个谱表
            last = end[-1]
            through = abs(s.y1 - staves[last].bottom) < 0.15 * staves[last].sp
            cands.append((s.x0, s, set(range(top[0], last + (1 if through else 0))), last))
    parent = list(range(len(staves)))

    def find(k):
        while parent[k] != k:
            k = parent[k]
        return k

    for x, s, covered, last in cands:
        for k in list(covered) + [last]:
            parent[find(k)] = find(min(covered | {last}))
    groups = collections.defaultdict(list)
    for k in range(len(staves)):
        groups[find(k)].append(k)
    systems = []
    for ks in sorted(groups.values()):
        sts = [staves[k] for k in ks]
        sy = System(sts[0].page, sts)
        for n, st in enumerate(sts):
            st.index, st.system = n, sy
        sp, x0, x1 = sy.sp, min(s.x0 for s in sts), max(s.x1 for s in sts)
        mine = sorted((c for c in cands if c[2] & set(ks)), key=lambda c: c[0])
        # 同一个横坐标上的几段线合起来看
        columns = []
        for c in mine:
            if columns and c[0] - columns[-1][0][0] < 0.1 * sp:
                columns[-1].append(c)
            else:
                columns.append([c])
        if len(ks) > 1:
            # 真正的小节线在每个谱表上都有；只贯穿一个谱表的是正好和五线一样高的符干
            columns = [col for col in columns if set(ks) <= set().union(*(c[2] for c in col))]
        else:
            # 单行谱：小节线比符干粗，以行末那条小节线的粗细为准
            tail = [c for col in columns for c in col if abs(c[0] - x1) < sp and c[1].w < 0.3 * sp]
            if tail:
                ref = tail[-1][1].w
                columns = [col for col in columns
                           if any(c[1].w > 0.3 * sp or abs(c[1].w - ref) < 0.2 * ref for c in col)]
        xs = []
        for col in columns:
            for c in col:
                c[1].used = True
            xs.append((col[0][0], max(c[1].w for c in col)))
        clusters = []
        for x, w in xs:
            if clusters and x - clusters[-1][-1][0] < 1.6 * sp:
                clusters[-1].append((x, w))
            else:
                clusters.append([(x, w)])
        sy.heavy_end = bool(clusters) and max(w for _, w in clusters[-1]) > 0.3 * sp
        sy.bars = [(c[0][0] + c[-1][0]) / 2 for c in clusters]
        inner = [(c[0][0] + c[-1][0]) / 2 for c in clusters if c[0][0] > x0 + sp and c[-1][0] < x1 - sp]
        sy.bounds = [x0] + inner + [x1]
        systems.append(sy)
    systems.sort(key=lambda s: s.staves[0].top)
    for i, sy in enumerate(systems):
        above = systems[i - 1].staves[-1].bottom if i else None
        below = systems[i + 1].staves[0].top if i + 1 < len(systems) else None
        top, bottom = sy.staves[0].top, sy.staves[-1].bottom
        sy.y0 = (above + top) / 2 if above is not None else max(0.0, top - 12 * sy.sp)
        sy.y1 = (bottom + below) / 2 if below is not None else min(height, bottom + 12 * sy.sp)
    return systems


def near_staff(staves, y):
    """纵向离得最近的谱表。"""
    return min(staves, key=lambda st: 0 if st.top <= y <= st.bottom else min(abs(y - st.top), abs(y - st.bottom)))


def system_of(systems, y):
    staves = [st for sy in systems for st in sy.staves]
    return near_staff(staves, y).system if staves else None


def staff_of(staves, x, y, ledgers):
    """这个符头属于哪个谱表：在谱表里或紧贴着的直接算；远的要看加线是从哪个谱表延伸出来的。"""
    best = near_staff(staves, y)
    ok = []
    for st in staves:
        if st.top - 0.75 * st.sp <= y <= st.bottom + 0.75 * st.sp:
            return st, True
        edge, sign = (st.top, -1) if y < st.top else (st.bottom, 1)
        need = int((abs(y - edge) + 0.25 * st.sp) // st.sp)
        if all(any(abs(l.y0 - (edge + sign * k * st.sp)) < 0.1 * st.sp and l.x0 - 0.3 * st.sp <= x <= l.x1
                   for l in ledgers) for k in range(1, need + 1)):
            ok.append((need, st))
    if ok:
        return min(ok, key=lambda o: o[0])[1], True
    return best, False


# ---------------------------------------------------------------- 一页上的符号

class Page:
    def __init__(self, doc, no, notes):
        page = doc[no]
        self.no, self.notes = no, notes
        self.width, self.height = page.rect.width, page.rect.height
        self.glyphs, self.texts, self.segs, self.polys, self.curves = load(doc, page)
        self.staves = find_staves(self.segs, no, self.width)
        self.systems = find_systems(self.staves, self.segs, self.glyphs, self.height) if self.staves else []
        self.events = []
        if not self.systems:
            return
        self.staves = [st for sy in self.systems for st in sy.staves]
        sizes = collections.Counter(round(g.size, 1) for g in self.glyphs if g.cp in HEAD)
        self.size = sizes.most_common(1)[0][0] if sizes else 4 * self.systems[0].sp
        self.heads, self.stems = [], []
        self._heads()
        self._stems()
        self._beams_flags()
        self._dots()
        self._events()
        self._trim()

    def _trim(self):
        """行首行尾没有任何音符和休止符的窄条不是小节。

        行末的是预告下一行的调号、拍号，行首的是谱号后面紧跟着的反复记号。"""
        for sy in self.systems:
            mine = [e for e in self.events if e.staff.system is sy]
            while len(sy.bounds) > 2:
                last = len(sy.bounds) - 2
                if not any(e.measure == last for e in mine) and sy.bounds[-1] - sy.bounds[-2] < 12 * sy.sp:
                    del sy.bounds[-1]
                elif not any(e.measure == 0 for e in mine) and sy.bounds[1] - sy.bounds[0] < 12 * sy.sp:
                    del sy.bounds[1]
                else:
                    break
                for e in mine:
                    e.measure = sy.measure_at(e.x + 0.3 * e.staff.sp)

    def warn(self, sy, x, msg):
        self.notes.append((sy, x, msg))

    def _heads(self):
        for g in self.glyphs:
            if g.cp not in HEAD:
                continue
            sp = self.staves[0].sp
            ledgers = [s for s in self.segs if horizontal(s) and not s.used and s.x1 - s.x0 < 4 * sp
                       and abs(s.y0 - g.y) < 12 * sp and s.x0 - sp < g.x < s.x1 + sp]
            st, sure = staff_of(self.staves, g.x, g.y, ledgers)
            sy = st.system
            p = st.pos(g.y)
            h = Head(g, st, round(p), HEAD[g.cp], g.size < 0.9 * self.size)
            if abs(p - round(p)) > 0.2:
                self.warn(sy, g.x, f'有个符头不在线也不在间上（偏了 {p - round(p):+.2f} 格）')
            if not sure:
                self.warn(sy, g.x, '有个符头离两个谱表都远又没有加线，按较近的谱表处理')
            g.used = True
            self.heads.append(h)

    def _stems(self):
        for s in self.segs:
            if s.used or not vertical(s) or s.dashed:
                continue
            sy = system_of(self.systems, (s.y0 + s.y1) / 2)
            if not sy or s.w > 0.25 * sy.sp:
                continue
            sp, d = sy.sp, s.w / 2
            mine = [h for h in self.heads if h.stem is None
                    and (abs(h.g.x + d - s.x0) < 0.12 * sp or abs(h.g.x1 - d - s.x0) < 0.12 * sp)
                    and s.y0 - 0.4 * sp <= h.g.y <= s.y1 + 0.4 * sp]
            if not mine:
                continue
            st = Stem(s, mine)
            lo, hi = min(h.g.y for h in mine), max(h.g.y for h in mine)
            st.up = (lo - s.y0) > (s.y1 - hi)
            st.tip = s.y0 if st.up else s.y1
            for h in mine:
                h.stem = st
            s.used = True
            self.stems.append(st)

    def _beams_flags(self):
        self.beams = []
        for pts in self.polys:
            xs = sorted({round(p[0], 1) for p in pts})
            if len(xs) != 2:
                continue
            left = sorted(p[1] for p in pts if abs(p[0] - xs[0]) < 0.1)
            right = sorted(p[1] for p in pts if abs(p[0] - xs[1]) < 0.1)
            if len(left) == 2 and len(right) == 2:
                self.beams.append((xs[0], xs[1], left, right))
        for st in self.stems:
            sp = st.heads[0].staff.sp
            near = min((h.g.y for h in st.heads), key=lambda y: abs(y - st.tip))
            for n, (x0, x1, left, right) in enumerate(self.beams):
                if not x0 - 0.1 * sp <= st.x <= x1 + 0.1 * sp:
                    continue
                t = (st.x - x0) / (x1 - x0) if x1 > x0 else 0
                top, bot = left[0] + t * (right[0] - left[0]), left[1] + t * (right[1] - left[1])
                mid = (top + bot) / 2
                # 符杠在符干的尖端一侧，不在符头那边
                if min(st.tip, near) - 0.2 * sp <= mid <= max(st.tip, near) + 0.2 * sp \
                        and abs(mid - near) > 0.8 * sp * (0.7 if st.heads[0].small else 1):
                    st.beams.append(n)
        for g in self.glyphs:
            if g.cp not in FLAG:
                continue
            cand = [st for st in self.stems if abs(g.x - st.x) < 0.3 * st.heads[0].staff.sp
                    and abs(g.y - st.tip) < 0.6 * st.heads[0].staff.sp]
            if cand:
                min(cand, key=lambda st: abs(g.y - st.tip)).flag = FLAG[g.cp]
                g.used = True

    def _dots(self):
        self.rests = []
        for g in self.glyphs:
            if g.cp in REST:
                sy = system_of(self.systems, g.y)
                if sy:
                    st = min(sy.staves, key=lambda s: abs(g.y - (s.top + s.bottom) / 2))
                    self.rests.append(Ev('rest', g.x, st, REST[g.cp], y=g.y))
                    self.rests[-1].g = g
                    g.used = True
        for g in self.glyphs:
            if g.cp != DOT:
                continue
            sy = system_of(self.systems, g.y)
            if not sy:
                continue
            sp = sy.sp
            cand = []
            for h in self.heads:
                gap = g.x - h.g.x1
                dy = min(abs(g.y - h.g.y), abs(g.y - h.g.y + sp / 2), abs(g.y - h.g.y - sp / 2))
                if -0.1 * sp < gap < 2.4 * sp and dy < 0.2 * sp:
                    cand.append((gap, abs(g.y - h.g.y), h))
            for r in self.rests:
                gap = g.x - r.g.x1
                if -0.1 * sp < gap < 1.6 * sp and abs(g.y - r.y) < 1.6 * sp:
                    cand.append((gap, abs(g.y - r.y), r))
            if not cand:
                self.warn(sy, g.x, '有个附点找不到它属于哪个音')
                continue
            target = min(cand, key=lambda c: (round(c[0] / sp, 1), c[1]))[2]
            g.used = True
            if isinstance(target, Head):
                target.dots.append(g.x)
            else:
                target.dots += 1

    def _events(self):
        groups = {}
        for h in self.heads:
            if h.stem:
                groups.setdefault(id(h.stem), []).append(h)
            elif h.base == 1:
                # 全音符没有符干：同一谱表、横向挨着的算一个和弦
                key = next((k for k, hs in groups.items() if isinstance(k, tuple) and hs[0].staff is h.staff
                            and abs(hs[0].g.x - h.g.x) < 1.6 * h.staff.sp), None)
                groups.setdefault(key or ('whole', id(h)), []).append(h)
            else:
                self.warn(h.staff.system, h.g.x, '有个符头没有符干')
                groups[('lone', id(h))] = [h]
        for hs in groups.values():
            st = hs[0].stem
            hs.sort(key=lambda h: h.g.y)
            sp = hs[0].staff.sp
            if st:
                d = st.seg.w / 2
                side = [h for h in hs if abs((h.g.x1 - d if st.up else h.g.x + d) - st.x) < 0.12 * sp] or hs
                x = min(h.g.x for h in side)
                base = hs[0].base
                if base == 4:
                    base = 8 * 2 ** (len(st.beams) - 1) if st.beams else st.flag or 4
            else:
                x, base = min(h.g.x for h in hs), hs[0].base
            staff = collections.Counter(id(h.staff) for h in hs).most_common(1)[0][0]
            staff = next(h.staff for h in hs if id(h.staff) == staff)
            if len({id(h.staff) for h in hs}) > 1:
                self.warn(staff.system, x, '一个和弦的音跨了两个谱表，按主要的那个谱表处理')
            cols = []
            for h in hs:
                for dx in h.dots:
                    if not any(abs(dx - c) < 0.3 * sp for c in cols):
                        cols.append(dx)
            ev = Ev('note', x, staff, base, hs, len(cols), st.up if st else None, all(h.small for h in hs), stem=st)
            for h in hs:
                h.ev = ev
            self.events.append(ev)
        self.events += self.rests
        for ev in self.events:
            ev.measure = ev.staff.system.measure_at(ev.x + 0.3 * ev.staff.sp)


# ---------------------------------------------------------------- 节奏：分声部、定位置

def solve_staff(evs, length, sp):
    """把一个谱表在一小节里的音分给最多两个声部，并算出每个音的位置。

    返回若干种可能的解 [(代价, [声部1, 声部2])]，声部是按时间排好的事件列表，事件的 onset 已填。
    """
    evs = sorted(evs, key=lambda e: e.x)
    if not evs:
        return [(0, [])]
    wholes = [e for e in evs if e.kind == 'rest' and e.base == 1]
    if len(evs) == 1 and wholes:
        evs[0].whole_measure = True
    out = []
    total = sum(e.dur(length) for e in evs)
    same = any(b.x - a.x < 0.3 * sp for a, b in zip(evs, evs[1:]))
    if total == length and not same:
        t = F(0)
        plan = []
        for e in evs:
            plan.append((e, 1, t))
            t += e.dur(length)
        return [(0, plan)]
    # 两个声部：按横向顺序逐个分配，要求每个声部首尾相接、同一列的音同时开始
    best = []

    def prefer(e):
        """这个音看上去更像第几声部：符干朝上是第一声部，朝下是第二声部；休止符看它被挪到了上面还是下面。"""
        if e.kind == 'note':
            return None if e.up is None else (1 if e.up else 2)
        off = e.staff.pos(e.y) - (2 if e.base == 1 else 4)
        return 1 if off < -0.5 else 2 if off > 0.5 else None

    def go(i, ends, plan, cost, last):
        if len(best) > 64 or cost > 6:
            return
        if i == len(evs):
            miss = sum(length - t for t in ends if t > 0)
            if all(t <= length for t in ends):
                best.append((cost + 4 * sum(1 for t in ends if 0 < t < length), list(plan), miss))
            return
        e = evs[i]
        for v in (0, 1):
            t = ends[v]
            if last is not None:
                lx, lt = last
                if e.x - lx < 0.3 * sp and t != lt:
                    continue
                if t < lt or (e.x - lx > 1.8 * sp and t == lt):
                    continue
            d = e.dur(length)
            if t + d > length:
                continue
            p = prefer(e)
            c = cost + (0 if p is None or p == v + 1 else 1)
            ends[v] += d
            plan.append((e, v + 1, t))
            go(i + 1, ends, plan, c, (e.x, t))
            plan.pop()
            ends[v] -= d

    for w in ([False], [True, False])[bool(wholes)]:
        for e in wholes:
            e.whole_measure = w
        go(0, [F(0), F(0)], [], 0, None)
        if best:
            break
    best.sort(key=lambda b: (b[0], b[2]))
    seen = []
    for cost, plan, miss in best:
        key = [(id(e), v, t) for e, v, t in plan]
        if key not in seen:
            seen.append(key)
            out.append((cost, plan))
    if not out:
        # 解不出来：按一个声部顺着排，交给编译器报错
        t, plan = F(0), []
        for e in evs:
            plan.append((e, 1, t))
            t += e.dur(length)
        out.append((99, plan))
    return out[:6]


def solve_measure(by_staff, length, sp):
    """各谱表分别求解，再挑一组在横向位置上互相不矛盾的。"""
    options = [solve_staff(evs, length, sp) for evs in by_staff]
    best = None
    for combo in itertools.product(*options):
        pts = sorted((e.x, t) for _, plan in combo for e, v, t in plan
                     if not (e.kind == 'rest' and e.base == 1))
        clash = sum(1 for a, b in zip(pts, pts[1:]) if b[1] < a[1] and b[0] - a[0] > 0.3 * sp)
        cost = sum(c for c, _ in combo) + 3 * clash
        if best is None or cost < best[0]:
            best = (cost, combo, clash)
    cost, combo, clash = best
    for _, plan in combo:
        for e, v, t in plan:
            e.voice, e.onset = v, t
    return cost, clash


# ---------------------------------------------------------------- 整份乐谱

class Reader:
    def __init__(self, path, pick=None):
        self.doc = pymupdf.open(path)
        self.raw_notes = []
        self.pages = [Page(self.doc, i, self.raw_notes) for i in range(len(self.doc))]
        self.systems = [sy for p in self.pages for sy in p.systems]
        self.page_of = {id(sy): p for p in self.pages for sy in p.systems}
        self.notes = collections.defaultdict(list)  # 小节号 → 说明
        n = 0
        for sy in self.systems:
            sy.first = n
            n += len(sy.bounds) - 1
        self.count = n
        self.measures = [stf.Measure(i + 1) for i in range(n)]
        self.lengths = [F(4)] * n
        self.sigs = [(4, 4)] * n
        self.evs = collections.defaultdict(list)  # (小节序号, 谱表序号) → 事件
        self.meta = {}
        # 每行谱里转换哪几个谱表（从 0 数）。Staveflow 是钢琴谱，最多两个
        sizes = sorted({len(sy.staves) for sy in self.systems})
        most = sizes[-1] if sizes else 1
        self.pick = list(pick) if pick else list(range(min(most, 2)))
        self.staves = len(self.pick)
        self.general = []
        if self.systems and (max(self.pick) >= sizes[0] or len(set(self.pick)) != len(self.pick)):
            sys.exit(f'--staves 选的谱表不存在：每行谱有 {sizes[0]} 个谱表')
        if most > self.staves:
            self.general.append(f'每行有 {most} 个谱表，只转换了第 {"、".join(str(i + 1) for i in self.pick)} 个；'
                                '要换别的，用 --staves 指定（比如 --staves 2,3）')
        if len(sizes) > 1:
            self.general.append('各行的谱表数不一样（可能隐藏了空谱表），谱表的对应关系可能错位，请核对')

    def out_staff(self, st):
        """这个谱表在输出里是第几个（从 1 数），没被选中的返回 None。"""
        return self.pick.index(st.index) + 1 if st.index in self.pick else None

    def note(self, m, msg):
        if msg not in self.notes[m + 1]:
            self.notes[m + 1].append(msg)

    def run(self):
        for sy, x, msg in self.raw_notes:
            self.note(sy.first + sy.measure_at(x), msg)
        self.signatures()
        self.pitches()
        self.rhythm()
        self.ties()
        self.marks()
        self.header()
        self.unknown()
        return self.build()

    # ---- 谱号、调号、拍号

    def signatures(self):
        self.clefs = collections.defaultdict(list)  # 谱表 id → [(x, 字形位置, 参考音级)]
        self.keys = {}  # 小节序号 → 升降号个数
        time = {}
        for p in self.pages:
            for g in p.glyphs:
                sy = system_of(p.systems, g.y)
                if not sy:
                    continue
                if g.cp in CLEF:
                    st = min(sy.staves, key=lambda s: abs(g.y - (s.top + s.bottom) / 2))
                    self.clefs[id(st)].append((g.x, round(st.pos(g.y)), CLEF[g.cp]))
                    g.used = True
                elif 0xE080 <= g.cp <= 0xE08B:
                    g.used = True
                    st = min(sy.staves, key=lambda s: abs(g.y - (s.top + s.bottom) / 2))
                    if st.index:
                        continue
                    m = sy.first + sy.measure_at(g.x)
                    # 写在一行末尾的是下一行的预告
                    if not any(e.x > g.x for e in p.events if e.staff.system is sy and sy.first + e.measure == m):
                        m += 1
                    if g.cp == 0xE08A:
                        time[m] = {'num': '4', 'den': '4'}
                    elif g.cp == 0xE08B:
                        time[m] = {'num': '2', 'den': '2'}
                    else:
                        part = 'num' if st.pos(g.y) < 4 else 'den'
                        time.setdefault(m, {'num': '', 'den': '', 'xs': {}})
                        time[m].setdefault('xs', {})
                        time[m]['xs'].setdefault(part, []).append((g.x, str(g.cp - 0xE080)))
        sig = (4, 4)
        for m in range(self.count):
            t = time.get(m)
            if t:
                for part in ('num', 'den'):
                    if t.get('xs', {}).get(part):
                        t[part] = ''.join(d for _, d in sorted(t['xs'][part]))
                if t['num'] and t['den']:
                    sig = (int(t['num']), int(t['den']))
                    self.measures[m].time = sig if m else None
            self.sigs[m] = sig
            self.lengths[m] = F(4 * sig[0], sig[1])
        for v in self.clefs.values():
            v.sort()

    def clef_at(self, st, x):
        cs = self.clefs.get(id(st)) or []
        use = [c for c in cs if c[0] <= x] or cs[:1]
        if not use:
            # 这一行没画谱号：沿用上一行同一个位置的谱表
            k = self.systems.index(st.system)
            for sy in reversed(self.systems[:k]):
                if st.index < len(sy.staves) and self.clefs.get(id(sy.staves[st.index])):
                    return self.clefs[id(sy.staves[st.index])][-1]
            return (0, 6, ('G', 32)) if st.index == 0 else (0, 2, ('F', 24))
        return use[-1]

    def pitches(self):
        """音高 = 谱号 + 位置，再加上调号、临时记号。"""
        accs = []
        for p in self.pages:
            for g in p.glyphs:
                if g.cp in ACC:
                    sy = system_of(p.systems, g.y)
                    if sy:
                        accs.append((p, sy, g))
        heads = [(p, h) for p in self.pages for h in getattr(p, 'heads', [])]
        loose = []
        for p, sy, g in accs:
            sp = sy.sp
            cand = [h for q, h in heads if q is p and h.staff.system is sy and abs(h.g.y - g.y) < 0.2 * sp
                    and 0 < h.g.x - g.x < 7 * sp and sy.measure_at(h.g.x) == sy.measure_at(g.x1)]
            cand.sort(key=lambda h: h.g.x)
            # 紧贴符头左边才算它的临时记号；和弦里错开排的几个记号之间也是紧挨着的
            beside = cand and cand[0].stem is not None and any(
                q is p and o.stem is cand[0].stem and -0.3 * sp < o.g.x - g.x1 < 0.7 * sp for q, o in heads)
            if cand and (cand[0].g.x - g.x1 < 0.7 * sp or beside):
                cand[0].acc = ACC[g.cp]
                g.used = True
                g.chain = cand[0]
            else:
                loose.append((p, sy, g, cand))
        changed = True
        while changed:
            changed = False
            for item in list(loose):
                p, sy, g, cand = item
                near = [o for q, s2, o in accs if q is p and getattr(o, 'chain', None) is not None
                        and 0 < o.x - g.x1 < 0.7 * sy.sp and abs(o.y - g.y) < 6 * sy.sp]
                if near and cand and cand[0].acc is None and cand[0].stem is near[0].chain.stem:
                    cand[0].acc = ACC[g.cp]
                    g.used, g.chain = True, cand[0]
                    loose.remove(item)
                    changed = True
        # 剩下没挨着符头的是调号
        ks = collections.defaultdict(list)
        for p, sy, g, cand in loose:
            st = min(sy.staves, key=lambda s: abs(g.y - (s.top + s.bottom) / 2))
            k = sy.measure_at(g.x)
            evs = [e for e in p.events if e.staff.system is sy and e.measure == k]
            g.used = True
            if any(e.x < g.x for e in evs) and any(e.x > g.x for e in evs):
                # 两边都有音符的不是调号，是离符头比较远的临时记号
                if cand and cand[0].acc is None:
                    cand[0].acc = ACC[g.cp]
                    self.note(sy.first + k, '有个升降号离符头比较远，已算给它右边同一高度的音，请核对')
                else:
                    self.note(sy.first + k, '有个升降号找不到对应的音符，已忽略，请核对')
                continue
            if not any(e.x > g.x for e in evs):
                # 后面没有音符：是预告。行末的不用管，下一行开头会再写一遍
                if k == len(sy.bounds) - 2:
                    continue
                k += 1
            ks[(sy.first + k, st.index)].append(g)
        key = 0
        for m in range(self.count):
            gs = next((ks[(m, i)] for i in self.pick + list(range(8)) if ks.get((m, i))), None)
            if gs:
                sharps = sum(1 for g in gs if ACC[g.cp] == 1)
                flats = sum(1 for g in gs if ACC[g.cp] == -1)
                new = sharps if sharps else -flats
                if sharps and flats:
                    self.note(m, f'调号里同时有升号和降号，按 {new:+d} 处理，请核对')
                if new != key or m == 0:
                    self.measures[m].key = new if m else None
                    if m == 0:
                        self.meta['key'] = str(new)
                key = new
            self.keys[m] = key
        self.meta.setdefault('key', '0')
        order = [3, 0, 4, 1, 5, 2, 6]  # 升号依次加在 F C G D A E B 上
        for p in self.pages:
            for sy in p.systems:
                for st in sy.staves:
                    hs = sorted((h for h in p.heads if h.staff is st), key=lambda h: h.g.x)
                    state, cur = {}, None
                    for h in hs:
                        m = sy.first + sy.measure_at(h.g.x + 0.3 * sy.sp)
                        if m != cur:
                            state, cur = {}, m
                        _, cpos, (_, ref) = self.clef_at(st, h.g.x)
                        h.diat = ref + cpos - h.pos
                        k = self.keys.get(m, 0)
                        step = h.diat % 7
                        base = 1 if step in order[:max(k, 0)] else -1 if step in order[::-1][:max(-k, 0)] else 0
                        if h.acc is not None:
                            state[h.diat] = h.acc
                        h.alter = state.get(h.diat, base)

    # ---- 节奏

    def rhythm(self):
        for p in self.pages:
            self.tuplets(p)
            for ev in p.events:
                sy = ev.staff.system
                self.evs[(sy.first + ev.measure, ev.staff.index)].append(ev)
        for m in range(self.count):
            length = self.lengths[m]
            sp = self.system_of_measure(m).sp
            by_staff = []
            for s in self.pick:
                evs = sorted(self.evs[(m, s)], key=lambda e: e.x)
                pending = []
                real = []
                for e in evs:
                    if e.grace:
                        pending.append(e)
                    else:
                        if e.kind == 'note':
                            e.graces, pending = pending, []
                        real.append(e)
                if pending:
                    self.note(m, '小节末尾有倚音，后面没有主音，已丢弃')
                by_staff.append(real)
            # 不完整小节（弱起、反复记号把一小节拆成两半）：各谱表都只有一个声部、长度一致但不满
            busy = [evs for evs in by_staff if evs and not (len(evs) == 1 and evs[0].kind == 'rest' and evs[0].base == 1)]
            totals = {sum((e.dur(length) for e in evs), F(0)) for evs in busy}
            single = all(b.x - a.x > 0.3 * sp for evs in busy for a, b in zip(evs, evs[1:]))
            if len(totals) == 1 and single and 0 < next(iter(totals)) < length:
                short = totals.pop()
                cost, clash = solve_measure(by_staff, short, sp)
                if not cost:
                    self.lengths[m] = short
                    self.measures[m].flags.append('pickup')
                    self.note(m, '不完整小节（弱起）' if m == 0 else '不完整小节' if m == self.count - 1 else
                              f'各声部都只有 {float(short):g} 拍，按不完整小节处理（反复、换段的地方常见），请核对')
                    continue
            cost, clash = solve_measure(by_staff, length, sp)
            for s, evs in enumerate(by_staff):
                voices = sorted({e.voice for e in evs})
                for v in voices:
                    tot = sum((e.dur(length) for e in evs if e.voice == v), F(0))
                    if tot != length and not (len(voices) > 1 and tot < length):
                        hand = 'RH' if s == 0 else 'LH'
                        self.note(m, f'{hand} 的时值合计 {float(tot):g} 拍，应为 {float(length):g} 拍：'
                                     '可能有连音、看漏的符号或隐藏的休止，请对着谱面核对')
                if len(voices) > 1:
                    self.note(m, f'{"RH" if s == 0 else "LH"} 按两个声部解析')
            if clash:
                self.note(m, '左右手在横向位置上对不齐，声部划分可能有误')

    def system_of_measure(self, m):
        return next(sy for sy in reversed(self.systems) if sy.first <= m)

    def tuplets(self, p):
        """连音的数字是普通文字。数字落在哪一组符杠或哪个括号的范围里，那几个音就是连音。"""
        for t in p.texts:
            m = re.fullmatch(r'\s*(\d)(?::(\d))?\s*', t.s)
            if not m or 'talic' not in t.font:
                continue
            sy = system_of(p.systems, t.y)
            if not sy:
                continue
            sp = sy.sp
            n = int(m.group(1))
            normal = int(m.group(2)) if m.group(2) else {2: 3, 3: 2, 4: 3, 5: 4, 6: 4, 7: 4, 9: 8}.get(n)
            cx = (t.x + t.x1) / 2
            if not normal or (t.x < sy.bounds[0] + 2 * sp and t.y < sy.staves[0].top):
                continue  # 行首的小节号
            # 括号：数字两侧同一高度上的短横线
            arms = [s for s in p.segs if not s.used and not vertical(s) and abs((s.y0 + s.y1) / 2 - t.y + t.size * 0.3) < 1.5 * sp
                    and s.length > 0.5 * sp and (abs(s.x1 - t.x) < 1.5 * sp or abs(s.x0 - t.x1) < 1.5 * sp)]
            span = None
            if len(arms) >= 2:
                span = (min(s.x0 for s in arms) - 0.3 * sp, max(s.x1 for s in arms) + 0.3 * sp)
            cand = [e for e in p.events if e.staff.system is sy and not e.grace
                    and min(abs(t.y - e.staff.top), abs(t.y - e.staff.bottom)) < 8 * sp]
            if span:
                group = [e for e in cand if span[0] <= e.x + 0.6 * sp <= span[1]]
            else:
                beams = [b for b in set(i for e in cand if e.stem for i in e.stem.beams)
                         if p.beams[b][0] - sp <= cx <= p.beams[b][1] + sp
                         and min(abs(t.y - y) for y in p.beams[b][2] + p.beams[b][3]) < 3 * sp]
                group = [e for e in cand if e.stem and set(e.stem.beams) & set(beams)]
            staff = collections.Counter(id(e.staff) for e in group).most_common(1)
            group = [e for e in group if id(e.staff) == staff[0][0]] if staff else []
            if len(group) < 2:
                continue
            for e in group:
                e.tuplet = (n, normal)
            self.note(sy.first + sy.measure_at(cx), f'这里有 {n} 连音，请核对它包含哪几个音')

    # ---- 延音线

    def ties(self):
        pending = {}
        for k, sy in enumerate(self.systems):
            p = self.page_of[id(sy)]
            sp = sy.sp
            heads = [h for h in p.heads if h.staff.system is sy and h.ev and not h.ev.grace and h.ev.onset is not None]
            incoming, pending = pending, {}
            for (idx, diat, alter), src in incoming.items():
                tgt = [h for h in heads if h.staff.index == idx and h.diat == diat and h.ev.measure == 0
                       and h.ev.onset == 0]
                if tgt:
                    src.tie = True
                    tgt[0].alter = src.alter
            for c in p.curves:
                (ax, ay), (bx, by) = sorted([c['a'], c['b']])
                if bx - ax > 40 * sp:
                    continue
                # 延音线要么贴在符头右侧，要么拱在符头上方或下方：起点在符头的右半边到右边一格之内
                a = [h for h in heads if abs(h.g.y - ay) < 1.3 * sp
                     and h.g.x + 0.3 * (h.g.x1 - h.g.x) <= ax <= h.g.x1 + sp]
                b = [h for h in heads if abs(h.g.y - by) < 1.3 * sp
                     and h.g.x - sp <= bx <= h.g.x1 - 0.3 * (h.g.x1 - h.g.x)]
                pairs = [(abs(ha.g.y - ay), ha, hb) for ha in a for hb in b
                         if ha.staff is hb.staff and ha.pos == hb.pos and ha is not hb and self.follows(sy, ha, hb)]
                if pairs and abs(ay - by) < 0.3 * sp:
                    _, ha, hb = min(pairs, key=lambda q: q[0])
                    ha.tie = True
                    hb.alter = ha.alter
                    continue
                a = sorted((h for h in a if abs(h.g.y - ay) < 1.3 * sp), key=lambda h: abs(h.g.y - ay))[:1]
                if not a:
                    continue
                # 一行的末尾：延音线画到小节线外面，下一行的第一个音接着
                last = max((e.x for e in p.events if e.staff.system is sy), default=0)
                if bx > last + 1.2 * sp and bx > sy.bounds[-1] - 1.5 * sp:
                    for ha in a:
                        if ha.ev.measure == len(sy.bounds) - 2 and self.ends_at_bar(sy, ha):
                            pending[(ha.staff.index, ha.diat, ha.alter)] = ha

    def follows(self, sy, ha, hb):
        la = self.lengths[sy.first + ha.ev.measure]
        ta = sum(self.lengths[sy.first:sy.first + ha.ev.measure], F(0)) + ha.ev.onset + ha.ev.dur(la)
        tb = sum(self.lengths[sy.first:sy.first + hb.ev.measure], F(0)) + hb.ev.onset
        return ta == tb

    def ends_at_bar(self, sy, h):
        length = self.lengths[sy.first + h.ev.measure]
        return h.ev.onset + h.ev.dur(length) == length

    # ---- 力度、踏板、八度记号

    def time_at(self, sy, x, snap='near'):
        """横坐标 → (小节序号, 小节内的拍数)。snap='next' 取右边最近的一个音，用于线条的末端。"""
        p = self.page_of[id(sy)]
        k = sy.measure_at(x)
        m = sy.first + k
        cols = sorted({(e.x, e.onset) for e in p.events
                       if e.staff.system is sy and e.measure == k and e.onset is not None and not e.grace})
        if not cols:
            return m, F(0)
        if snap == 'next':
            later = [c for c in cols if c[0] > x - 0.3 * sy.sp]
            return (m, later[0][1]) if later else (m, self.lengths[m])
        return m, min(cols, key=lambda c: abs(c[0] - x))[1]

    def marks(self):
        for k, sy in enumerate(self.systems):
            p = self.page_of[id(sy)]
            sp = sy.sp
            mine = []
            for g in p.glyphs:
                if g.cp in (PED, PED_UP):
                    # 踏板记号总在它所属那行谱的下面，可能离得很远
                    over = [st for st in p.staves if st.bottom < g.y]
                    own = over[-1].system if over else p.systems[0]
                else:
                    own = system_of(p.systems, g.y)
                if own is sy:
                    mine.append(g)
            # 力度：相邻的字母拼成一个记号
            dyn = sorted((g for g in mine if g.cp in DYN), key=lambda g: (round(g.y), g.x))
            groups = []
            for g in dyn:
                g.used = True
                if groups and abs(groups[-1][-1].y - g.y) < 0.5 * sp and -0.3 * sp < g.x - groups[-1][-1].x1 < 0.5 * sp:
                    groups[-1].append(g)
                else:
                    groups.append([g])
            for gs in groups:
                name = ''.join(DYN[g.cp] for g in gs)
                m, at = self.time_at(sy, (gs[0].x + gs[-1].x1) / 2 - 0.6 * sp)
                if name in stf.DYNAMICS:
                    # 力度写在它所属谱表的下面
                    above = [s for s in sy.staves if s.top < gs[0].y]
                    staff = self.out_staff(above[-1] if above else sy.staves[0])
                    if staff:
                        self.measures[m].marks.append(stf.Mark('dyn', name, at, staff))
                else:
                    self.note(m, f'力度记号 {name} 没有转换')
            # 踏板
            hooks = [s for s in p.segs if vertical(s) and not s.used and 0.3 * sp < s.length < 3 * sp]
            lines = [s for s in p.segs if horizontal(s) and not s.used and not s.dashed]
            for g in sorted((g for g in mine if g.cp in (PED, PED_UP)), key=lambda g: g.x):
                g.used = True
                over = [st for st in sy.staves if st.bottom < g.y]
                staff = self.out_staff(over[-1]) if over else self.staves
                if not staff:
                    continue
                if g.cp == PED_UP:
                    m, at = self.time_at(sy, g.x)
                    self.measures[m].marks.append(stf.Mark('ped', 'stop', at, staff))
                    continue
                paren = any('(' in t.s and 0 < g.x - t.x < 2 * sp and abs(t.y - g.y) < sp for t in p.texts)
                if not paren:
                    m, at = self.time_at(sy, g.x + 0.3 * sp)
                    self.measures[m].marks.append(stf.Mark('ped', 'start', at, staff))
                line = [s for s in lines if abs(s.y0 - g.y) < 1.2 * sp and -0.5 * sp < s.x0 - g.x1 < 3 * sp]
                if not line:
                    continue
                end = max(line, key=lambda s: s.x1)
                end.used = True
                if any(abs(h.x0 - end.x1) < 0.2 * sp and min(abs(h.y0 - end.y0), abs(h.y1 - end.y0)) < 0.2 * sp
                       for h in hooks):
                    m, at = self.time_at(sy, end.x1, 'next')
                    self.measures[m].marks.append(stf.Mark('ped', 'stop', at, staff))
            # 八度记号
            for g in sorted((g for g in mine if g.cp in OTTAVA), key=lambda g: g.x):
                g.used = True
                size, way = OTTAVA[g.cp]
                near = [s for s in p.segs if not s.used and g.y - 3 * sp < s.y0 < g.y + 1.5 * sp
                        and g.y - 3 * sp < s.y1 < g.y + 1.5 * sp and s.x0 > g.x - sp]
                run = sorted((s for s in near if horizontal(s)), key=lambda s: s.x0)
                x1, line_y = g.x1, None
                for s in run:
                    if s.x0 - x1 < 2 * sp and (line_y is None or abs(s.y0 - line_y) < 0.2 * sp):
                        x1, line_y = max(x1, s.x1), s.y0
                        s.used = True
                hook = [s for s in near if vertical(s) and abs(s.x0 - x1) < 0.5 * sp] if line_y is not None else []
                above = [s for s in sy.staves if s.top > g.y]
                below = [s for s in sy.staves if s.bottom < g.y]
                if not way and hook:
                    way = 1 if max(s.y1 for s in hook) > line_y + 0.3 * sp else -1
                if not way:
                    way = 1 if above and (not below or above[0].top - g.y < g.y - below[-1].bottom) else -1
                st = (above[0] if above else sy.staves[-1]) if way > 0 else (below[-1] if below else sy.staves[0])
                hit = [h for h in p.heads if h.staff is st and g.x - 0.5 * sp <= h.g.x
                       and ((h.g.x + h.g.x1) / 2 < x1 if hook else h.g.x <= x1 + 0.3 * sp)]
                for h in hit:
                    h.diat += way * (7 if size == 8 else 14)
                evs = sorted({id(h.ev): h.ev for h in hit if h.ev and not h.ev.grace
                              and h.ev.onset is not None}.values(), key=lambda e: (e.measure, e.onset))
                if not evs:
                    self.note(sy.first + sy.measure_at(g.x), '八度记号下面没有找到音符')
                    continue
                name = {(8, 1): '8va', (8, -1): '8vb', (15, 1): '15ma', (15, -1): '15mb'}[(size, way)]
                first, last = evs[0], evs[-1]
                length = self.lengths[sy.first + last.measure]
                later = [e.onset for e in p.events if e.staff is st and e.measure == last.measure and not e.grace
                         and e.onset is not None and e.onset > last.onset and e not in evs]
                stop = min([last.onset + last.dur(length)] + later)
                if not self.out_staff(st):
                    continue
                self.measures[sy.first + first.measure].marks.append(
                    stf.Mark('ottava', name + '(', first.onset, self.out_staff(st)))
                self.measures[sy.first + last.measure].marks.append(
                    stf.Mark('ottava', name + ')', stop, self.out_staff(st)))
                self.note(sy.first + first.measure, f'{name}：音高已按实际发声写，核对它盖住的是哪几个音（编译时会列出来）')
            # 反复记号
            for g in mine:
                if g.cp in REPEAT_DOT:
                    g.used = True
                    # 两个点在小节线左边是反复结束，在右边是反复开始
                    b = min(sy.bars or sy.bounds, key=lambda x: abs(x - g.x))
                    m = sy.first + sy.measure_at(g.x)
                    flag, what = (':|', '反复结束记号') if g.x < b else ('|:', '反复开始记号')
                    if flag not in self.measures[m].flags:
                        self.measures[m].flags.append(flag)
                        self.note(m, what + '，请核对')
                elif g.cp in (SEGNO, CODA):
                    g.used = True
                    m = sy.first + sy.measure_at(g.x)
                    self.measures[m].flags.append('segno' if g.cp == SEGNO else 'coda')
                    self.note(m, '跳转记号，请核对跳转关系（D.S.、To Coda 等文字没有自动转换）')
        # 八度记号跨行时谱面上画成两段，上一行画到行末、下一行从头接着画：合成一条
        for m, (a, b) in enumerate(zip(self.measures, self.measures[1:])):
            for stop in [k for k in a.marks if k.kind == 'ottava' and k.value.endswith(')') and k.at == self.lengths[m]]:
                again = [k for k in b.marks if k.kind == 'ottava' and k.value == stop.value[:-1] + '('
                         and k.at == 0 and k.staff == stop.staff]
                if again:
                    a.marks.remove(stop)
                    b.marks.remove(again[0])

    # ---- 标题、速度、谱面上的文字

    def metronome(self):
        """「♩ = 120」：音符是乐谱字形，等号和数字是普通文字。换算成每分钟多少个四分音符。"""
        for p in self.pages:
            for g in sorted((g for g in p.glyphs if g.cp in MET), key=lambda g: (g.y, g.x)):
                sy = system_of(p.systems, g.y)
                if not sy:
                    continue
                sp = sy.sp
                dots = [d for d in p.glyphs if d.cp == MET_DOT and 0 < d.x - g.x < 2 * sp and abs(d.y - g.y) < sp]
                for t in p.texts:
                    num = re.match(r'\s*=\s*(\d+(?:\.\d+)?)', t.s)
                    if num and abs(t.y - g.y) < 1.5 * sp and -sp < t.x - g.x1 < 4 * sp:
                        break
                else:
                    continue
                g.used = True
                for d in dots:
                    d.used = True
                t.s = t.s[num.end():]
                bpm = f'{float(num.group(1)) * float(MET[g.cp]) * (1.5 if dots else 1):g}'
                m, at = self.time_at(sy, g.x)
                if m == 0 and at == 0 and 'tempo' not in self.meta:
                    self.meta['tempo'] = bpm
                else:
                    self.measures[m].marks.append(stf.Mark('tempo', bpm, at, 1))

    def header(self):
        if not self.systems:
            return
        self.metronome()
        first = self.systems[0]
        p = self.pages[first.page]
        top = [t for t in p.texts if t.y < first.staves[0].top and t.s.strip()]
        lines = []
        for t in sorted(top, key=lambda t: (round(t.y), t.x)):
            if lines and abs(lines[-1].y - t.y) < 0.3 * t.size and t.x - lines[-1].x1 < 2 * t.size:
                lines[-1].s += t.s
                lines[-1].x1 = t.x1
            else:
                lines.append(Text(t.s, t.x, t.y, t.x1, t.size, t.font))
        if lines:
            big = max(lines, key=lambda t: t.size)
            self.meta['title'] = big.s.strip()
            rest = [t for t in lines if t is not big]
            for t in rest:
                s = t.s.strip()
                bold = 'Bold' in t.font
                word = next((w for w in re.findall(r'[a-z]+', s.lower()) if w in TEMPO_WORDS), None)
                if bold and t.y > big.y and t.x < first.bounds[1] and word:
                    self.meta['tempo-text'] = s
                    if 'tempo' not in self.meta:
                        self.meta['tempo'] = str(TEMPO_WORDS[word])
                        self.general.append(f'谱面只有速度文字 {s}，没有数字，按每分钟 {TEMPO_WORDS[word]} 拍处理')
                elif re.match(r'(?i)^(arr\.?|arranged by|编曲)', s):
                    self.meta['arranger'] = re.sub(r'(?i)^(arr\.?|arranged by|编曲)[\s:：]*', '', s)
                elif t.size < big.size and t.x > p.width * 0.55 and 'composer' not in self.meta:
                    self.meta['composer'] = re.sub(r'(?i)^(original|composer|music by|作曲|原唱)[\s:：]*', '', s)
                elif s and not re.fullmatch(r'\d+', s):
                    self.general.append(f'页眉文字：{s}')
        self.meta.setdefault('title', '')
        self.meta['time'] = f'{self.sigs[0][0]}/{self.sigs[0][1]}' if self.sigs else '4/4'
        if 'tempo' not in self.meta:
            self.meta['tempo'] = '100'
            self.general.append('谱面上没有找到速度，暂按每分钟 100 拍')
        # 行首的小节号可以用来核对小节数
        for sy in self.systems:
            p = self.pages[sy.page]
            for t in p.texts:
                if re.fullmatch(r'\d+', t.s.strip()) and abs(t.x - sy.bounds[0]) < 3 * sy.sp \
                        and 0 < sy.staves[0].top - t.y < 6 * sy.sp and 'talic' in t.font:
                    skipped = sum(1 for m in self.measures[:sy.first] if 'pickup' in m.flags)
                    if not 0 <= sy.first + 1 - int(t.s) <= skipped:
                        self.general.append(f'第 {sy.page + 1} 页有一行开头印着小节号 {t.s.strip()}，'
                                            f'但数下来是第 {sy.first + 1} 小节：小节线可能认漏或认多了')
        # 谱面中间的文字（rit.、cresc. 等）记在所在小节
        for p in self.pages:
            for t in p.texts:
                sy = system_of(p.systems, t.y)
                s = t.s.strip()
                if not sy or sy is first and t.y < first.staves[0].top - 4 * sy.sp:
                    continue
                if not sy.staves[0].top - 8 * sy.sp < t.y < sy.staves[-1].bottom + 8 * sy.sp:
                    continue
                m = sy.first + sy.measure_at(t.x)
                # 会改变演奏顺序的东西脚本不转换，但一定要说出来，否则就悄悄丢了
                if re.fullmatch(r'\d+(\s*[.,\-–]\s*\d+)*\.', s) and t.y < sy.staves[0].top:
                    self.note(m, f'这里有房子「{s}」，脚本不会转换：对着谱面在小节号后面写 [1、[2（最后一个房子不止一小节时，在它结束的那个小节再写 ]，见 format.md）')
                elif re.search(r'(?i)(\bD\.\s?[CS]\.|da capo|dal segno|\bcoda\b|\bfine\b)', s):
                    self.note(m, f'跳转文字「{s}」没有转换：对着谱面在小节号后面写 dc、ds、tocoda、fine（见 format.md）')
                elif len(s) >= 3 and re.search(r'[A-Za-z]{3}', s) and s != self.meta.get('tempo-text'):
                    self.note(m, f'谱面文字「{s}」没有转换')

    def unknown(self):
        seen = collections.Counter()
        for p in self.pages:
            for g in p.glyphs:
                if not g.used and not any(a <= g.cp <= b for a, b in IGNORED) and g.cp not in (0xE4E2,):
                    seen[g.cp] += 1
                    sy = system_of(p.systems, g.y)
                    if sy:
                        self.note(sy.first + sy.measure_at(g.x), f'有不认识的符号 U+{g.cp:04X}')
        for cp, n in seen.items():
            self.general.append(f'不认识的符号 U+{cp:04X} 出现 {n} 次（见各小节的说明）')

    # ---- 输出

    def build(self):
        sc = stf.Score(meta={k: self.meta[k] for k in ('title', 'composer', 'arranger', 'tempo', 'tempo-text',
                                                         'time', 'key') if self.meta.get(k)})
        sc.staves = self.staves
        if self.staves == 1:
            sc.meta['staves'] = '1'
        clefs = [{'G': 'G', 'F': 'F', 'C': 'C3'}[self.clef_at(st, st.x0 + 1)[2][0]]
                 for st in (self.systems[0].staves[i] for i in self.pick)] if self.systems else []
        if clefs and clefs != ['G', 'F'][:self.staves]:
            sc.meta['clefs'] = ' '.join(clefs)
        for m, meas in enumerate(self.measures):
            meas.sig, meas.length = self.sigs[m], self.lengths[m]
            length = self.lengths[m]
            for s in range(self.staves):
                evs = [e for e in self.evs[(m, self.pick[s])] if not e.grace and e.onset is not None]
                for v in sorted({e.voice for e in evs}):
                    mine = sorted((e for e in evs if e.voice == v), key=lambda e: e.onset)
                    voice = stf.Voice(s + 1, v)
                    at = F(0)
                    prev_beam = None
                    for e in mine:
                        if e.onset > at:
                            for base, dots in fill(e.onset - at):
                                voice.events.append(stf.Event('spacer', base=base, dots=dots, start=at,
                                                              dur=stf.note_value(base, dots)))
                                at += stf.note_value(base, dots)
                        for gr in e.graces:
                            voice.events.append(self.event(gr, length, True))
                        out = self.event(e, length, False)
                        beams = set(e.stem.beams) if e.stem else set()
                        out._beams = beams
                        voice.events.append(out)
                        at = e.onset + e.dur(length)
                    # 同一组符杠里相邻的音连起来
                    notes = [x for x in voice.events if x.kind == 'note' and not x.grace]
                    run = []
                    for x in notes + [None]:
                        if x is not None and x._beams and run and run[-1]._beams & x._beams:
                            run.append(x)
                            continue
                        if len(run) > 1:
                            for i, r in enumerate(run):
                                r.beam = 'begin' if i == 0 else 'end' if i == len(run) - 1 else 'continue'
                        run = [x] if x is not None and x._beams else []
                    if voice.events:
                        meas.voices.append(voice)
        sc.measures = self.measures
        return sc

    def event(self, e, length, grace):
        if e.kind == 'rest':
            whole = e.base == 1 and e.dur(length) == length and (e.whole_measure or length < 4)
            return stf.Event('rest', base=0 if whole else e.base, dots=e.dots, start=e.onset, dur=e.dur(length),
                             tuplet=e.tuplet)
        ps = [stf.Pitch(h.diat % 7, h.alter, h.diat // 7, tie=h.tie) for h in e.heads]
        return stf.Event('note', ps, base=e.base, dots=e.dots, tuplet=None if grace else e.tuplet, grace=grace,
                         start=e.onset or F(0), dur=F(0) if grace else e.dur(length))

    def layout(self):
        out = {'pages': [{'width': p.width, 'height': p.height} for p in self.pages], 'measures': []}
        for sy in self.systems:
            # 裁图的上下界一直到相邻那行谱的边上：踏板、八度记号常常比两行谱的中线离得还远
            same = [s for s in self.systems if s.page == sy.page]
            k = same.index(sy)
            y0 = same[k - 1].staves[-1].bottom + sy.sp if k else sy.y0
            y1 = same[k + 1].staves[0].top - sy.sp if k + 1 < len(same) else sy.y1
            for i in range(len(sy.bounds) - 1):
                out['measures'].append({'number': sy.first + i + 1, 'page': sy.page, 'x0': sy.bounds[i],
                                        'x1': sy.bounds[i + 1], 'y0': y0, 'y1': y1,
                                        'top': sy.staves[0].top, 'bottom': sy.staves[-1].bottom, 'sp': sy.sp,
                                        'staves': [[s.top, s.bottom] for s in sy.staves]})
        return out


def fill(gap):
    """把一段空白拆成若干个普通时值。"""
    out = []
    for base in (1, 2, 4, 8, 16, 32, 64):
        v = F(4, base)
        while gap >= v:
            out.append((base, 0))
            gap -= v
    return out


# ---------------------------------------------------------------- 判断 PDF 的种类

def probe(path):
    doc = pymupdf.open(path)
    music = images = paths = chars = 0
    fonts = collections.Counter()
    named = collections.Counter()
    for page in doc:
        images += len(page.get_images())
        paths += len(page.get_drawings())
        tables = glyph_tables(doc, page)
        for span in page.get_texttrace():
            table = tables.get(span['font']) or {}
            for ucs, gid, *_ in span['chars']:
                chars += 1
                if is_music(table.get(gid, ucs)):
                    music += 1
                    fonts[span['font']] += 1
        for f in page.get_fonts(full=True):
            named[f[3].split('+')[-1]] += 1
    kind = 'vector' if music > 50 else 'raster' if images and paths < 50 * len(doc) else 'other'
    print(f'{len(doc)} 页，{images} 张图片，{paths} 条矢量路径，{chars} 个字符，其中 {music} 个是 SMuFL 乐谱字形')
    print('字体：' + '、'.join(sorted(named)))
    if kind == 'vector':
        print('结论：vector —— 数字版乐谱，乐谱字体是 ' + '、'.join(fonts) + '。可以用 extract.py 直接读出音符。')
    elif kind == 'raster':
        print('结论：raster —— 扫描件或图片，里面没有可读的音符数据。要走看图转写的流程。')
    else:
        print('结论：other —— 是矢量 PDF，但音符不是 SMuFL 字形（可能是 LilyPond、Sibelius、Finale 导出的，'
              '或者字形被转成了轮廓）。extract.py 读不了，按图片处理。')
    return kind


def main(argv):
    if '--help' in argv or '-h' in argv:
        print(__doc__)
        return
    if len(argv) == 2 and argv[0] == '--probe':
        probe(argv[1])
        return
    pick = None
    if '--staves' in argv:
        i = argv.index('--staves')
        try:
            pick = [int(v) - 1 for v in argv[i + 1].split(',')]
            assert 1 <= len(pick) <= 2 and min(pick) >= 0
        except (IndexError, ValueError, AssertionError):
            sys.exit('--staves 后面写一个或两个谱表的序号，从上往下从 1 数，比如 --staves 2,3')
        argv = argv[:i] + argv[i + 2:]
    if len(argv) != 2:
        sys.exit(__doc__)
    out = pathlib.Path(argv[1])
    out.mkdir(parents=True, exist_ok=True)
    r = Reader(argv[0], pick)
    if not r.systems:
        sys.exit('没有找到五线谱。先用 --probe 看看这份 PDF 是不是数字版乐谱。')
    sc = r.run()
    head = ['从 PDF 自动读出的谱文。小节号下面带 # 说明的小节，都要对着谱面看一眼。'] + r.general
    text = ''.join(f'# {h}\n' for h in head) + '\n' + stf.to_text(sc, notes=r.notes)
    (out / 'score.txt').write_text(text, encoding='utf-8')
    (out / 'layout.json').write_text(json.dumps(r.layout(), ensure_ascii=False), encoding='utf-8')
    _, pr = stf.parse(text)
    notes = sum(len(e.pitches) for m in sc.measures for v in m.voices for e in v.events)
    print(f'{len(r.pages)} 页，{len(r.systems)} 行谱，{len(sc.measures)} 小节，{notes} 个音')
    for g in r.general:
        print('· ' + g)
    flagged = sorted(m for m, ns in r.notes.items() if ns)
    for m in flagged:
        for n in r.notes[m]:
            print(f'  第 {m} 小节：{n}')
    if pr:
        print(pr.report())
    print(f'已写入 {out / "score.txt"}（{len(pr.errors())} 处编译错误，{len(flagged)} 个小节带说明）')


if __name__ == '__main__':
    main(sys.argv[1:])
