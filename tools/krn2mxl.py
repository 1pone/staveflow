"""把 NIFC 的 Humdrum 乐谱转成 .mxl，补回 music21 不处理的踏板、力度、八度记号和速度。

uv run --no-project --with music21 python tools/krn2mxl.py 输入.krn 输出.mxl
修正项只针对肖邦 Op.48 No.1（048-1-BH-001.krn）。
"""
import re, sys, zipfile
from collections import Counter
from fractions import Fraction as F
import xml.etree.ElementTree as ET
import music21

src, dst = sys.argv[1:]
# 小节号 → 每分钟四分音符数；原谱只有文字术语，数值为编者按常见演奏取的近似值
TEMPO = {1: 52, 25: 46, 49: 88}
# 原始数据的录入错误：法、英初版（048_1-1a-Sm-001、048_1-1b-W-001）一致，且与曲中相同段落相符，只有它不同
FIXES = {
    43: ('24d#JJ 24F 24D# 24C#)', '24d#JJ 24B 24A 24F)'),  # 同第 41 小节末的和弦，高一个音
    51: ('[4dd\t', '4dd\t'),
    -51: ('[8ddL]', '[8ccL'),  # 同第 3 小节
    68: ("16dd'< 16a-'< 16e-'<\t.\t<", "16cc'< 16a-'< 16e-'<\t.\t<"),  # 同第 20 小节
    74: ('12EEE-L', '12CCCL'),
}
TITLE, COMPOSER = 'Nocturne in C minor, Op. 48 No. 1', 'Frédéric Chopin'
RIGHTS = 'Encoding (c) The Fryderyk Chopin Institute, chopinscores.org, CC BY 4.0. Modified for Staveflow.'

lines, trip, split, n = [], False, False, 0
for l in open(src, encoding='utf-8').read().splitlines():
    if l.startswith('=') and not l.startswith('=='):
        old = re.match(r'=(\d*)', l).group(1)
        if old:
            trip = old in ('41', '42', '45', '46')
        # 隐藏的小节线（换行处）不是真正的小节，首小节除外
        if '-' in l.split('\t')[0] and old != '1':
            continue
        n += 1
        l = '\t'.join(re.sub(r'^=\d*', f'={n}', t) for t in l.split('\t'))
        split = False
    elif trip and l[:1] not in '!*':
        l = re.sub(r'(?<![\d.])16(?!\d)', '24', l)  # 漏标的十六分三连音
    elif n == 27:
        # 最后一拍的和弦跨写在左手谱表上，连到下一小节右手的音就断了；照法、英初版归回右手
        cols = l.split('\t')
        if cols[0] in ('*^', '*v'):
            split = cols[0] == '*^'
            continue
        if split:
            l = '\t'.join([cols[0], cols[1], cols[3]])
    for k in (n, -n):
        if k in FIXES and FIXES[k][0] in l:
            l = l.replace(*FIXES.pop(k))
    lines.append(l)
assert not FIXES, FIXES

# 逐行推算时间：每行都是某个音的起点，也必然是之前某个音的终点
t, start, ends, marks = F(0), F(0), set(), {}
onsets = Counter()  # (小节, 拍位) → 音数，最后用来核对转换结果
bar = 0
def mark(kind, v):
    marks.setdefault(bar, []).append((t - start, kind, v))
for l in lines:
    if not l or l.startswith('!'):
        continue
    cols = l.split('\t')
    if l.startswith('='):
        if ends:
            t = max(ends)
        assert bar == 0 or t - start == 4, (bar, t - start)
        bar, start, ends = bar + 1, t, set()
    elif l.startswith('*'):
        for c in cols:
            if c in ('*ped', '*Xped'):
                mark('pedal', 'start' if c == '*ped' else 'stop')
            if c in ('*8va', '*X8va'):
                mark('8va', 'down' if c == '*8va' else 'stop')
    else:
        onsets[bar, t - start] += sum(bool(re.search('[a-gA-G]', k)) and not re.search('[qr]', k) for c in cols[:-1] for k in c.split(' '))
        durs = []
        for c in cols[:-1]:
            for tok in c.split(' ')[:1]:
                m = re.search(r'(\d+)(\.*)', tok)
                if m and 'q' not in tok:
                    d = F(4, int(m[1]))
                    durs.append(d * (2 - F(1, 2 ** len(m[2]))))
        m = re.match(r'(ppp|pp|p|mp|mf|fff|ff|f)(?![a-z])', cols[-1])
        if m:
            mark('dyn', m[1])
        ends |= {t + d for d in durs}
        # 倚音行不占时间
        if durs or any(re.search(r'\d', c) and 'q' not in c for c in cols[:-1]):
            later = [e for e in ends if e > t]
            t = min(later) if later else t
bars = bar - 1 if t == start else bar
print('小节', bars, '标记', {k: sum(1 for v in marks.values() for x in v if x[1] == k) for k in ('pedal', '8va', 'dyn')})

score = music21.converter.parseData('\n'.join(lines), format='humdrum')
# 声部在小节中途才开始时，导出会丢掉它的起始位置。这里只有第 45 小节颤音前的倚音，直接并入小节
for m in list(score.recurse().getElementsByClass('Measure')):
    for v in list(m.voices):
        if v.offset and all(x.duration.isGrace for x in v.notes):
            graces = [(v.offset + x.offset, x) for x in v.notes]
            m.remove(v)
            for at, x in graces:
                m.insert(at, x)
data = music21.musicxml.m21ToXml.GeneralObjectExporter(score).parse().decode()
root = ET.fromstring(re.sub(r'<!DOCTYPE[^>]*>', '', data))
for tag in ('work', 'movement-title', 'identification', 'credit', 'defaults'):
    for e in root.findall(tag):
        root.remove(e)
head = ET.fromstring(f'<h><work><work-title>{TITLE}</work-title></work><identification><creator type="composer">{COMPOSER}</creator><rights>{RIGHTS}</rights><source>https://github.com/pl-wnifc/humdrum-chopin-first-editions (048-1-BH-001)</source></identification></h>')
for i, e in enumerate(head):
    root.insert(i, e)

parts = root.findall('part')
assert len(parts) == 2
for pi, part in enumerate(parts):
    div = 1
    ms = part.findall('measure')
    assert len(ms) == bars, len(ms)
    for num, m in enumerate(ms, 1):
        m.set('number', str(num))
        d = m.find('attributes/divisions')
        div = int(d.text) if d is not None else div
        # music21 会漏掉和弦上的符杠，残缺的不如不要：删掉后由 Staveflow 按拍重连
        voices = sorted({x.text for x in m.iterfind('note/voice')})
        for x in m.findall('note'):
            for b in x.findall('beam') + x.findall('stem'):
                x.remove(b)
            if len(voices) > 1 and x.find('rest') is None and x.find('grace') is None:
                st = ET.Element('stem')
                st.text = 'up' if x.findtext('voice') == voices[0] else 'down'
                x.insert(list(x).index(x.find('type')) + 1 + len(x.findall('dot')) + len(x.findall('time-modification')), st)
        at = 1 if m.find('attributes') is not None else 0
        def direction(inner, sound=''):
            return ET.fromstring(f'<direction><direction-type>{inner}</direction-type>{sound}</direction>')
        if pi == 0 and num in TEMPO:
            m.insert(at, direction(f'<metronome><beat-unit>quarter</beat-unit><per-minute>{TEMPO[num]}</per-minute></metronome>', f'<sound tempo="{TEMPO[num]}"/>'))
        # 其余标记放在小节末尾，用 backup/forward 定位
        end = ET.SubElement(m, 'backup'); ET.SubElement(end, 'duration').text = str(4 * div)
        pos = F(0)
        for off, kind, v in marks.get(num, []):
            if kind == 'dyn':
                x = direction(f'<dynamics><{v}/></dynamics>')
            elif kind == 'pedal' and pi == 1:
                x = direction(f'<pedal type="{v}"/>')
            elif kind == '8va' and pi == 0:
                x = direction(f'<octave-shift type="{v}" size="8"/>')
            else:
                continue
            if off > pos:
                f = ET.SubElement(m, 'forward'); ET.SubElement(f, 'duration').text = str(int((off - pos) * div))
                pos = off
            m.append(x)
        if pos < 4:
            f = ET.SubElement(m, 'forward'); ET.SubElement(f, 'duration').text = str(int((4 - pos) * div))
# 每个音的起点都要和原始数据一致
got = Counter()
for part in parts:
    div = 1
    for num, m in enumerate(part.findall('measure'), 1):
        d = m.find('attributes/divisions')
        div = int(d.text) if d is not None else div
        pos = at = F(0)
        for x in m:
            size = F(int(x.findtext('duration') or 0), div)
            if x.tag == 'backup':
                pos -= size
            elif x.tag == 'forward':
                pos += size
            elif x.tag == 'note' and x.find('grace') is None:
                if x.find('chord') is None:
                    at, pos = pos, pos + size
                got[num, at] += x.find('pitch') is not None
assert +got == +onsets, sorted(set((+got).items()) ^ set((+onsets).items()))
xml = '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(root, encoding='unicode')
with zipfile.ZipFile(dst, 'w', zipfile.ZIP_DEFLATED) as z:
    z.writestr('META-INF/container.xml', '<?xml version="1.0"?><container><rootfiles><rootfile full-path="score.xml"/></rootfiles></container>')
    z.writestr('score.xml', xml)
