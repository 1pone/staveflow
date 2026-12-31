"""谱文：每个声部一行的钢琴谱记法，供人和 agent 读写，再编译成 MusicXML。

格式说明见 ../references/format.md。这个模块只用标准库，提供这几件事：
读谱文（parse）、写 MusicXML（to_musicxml / write）、按反复和跳转展开演奏顺序（playback_order）、
读 MusicXML 的音符和曲式（read_notes / read_form）。
"""
import io
import math
import re
import zipfile
from dataclasses import dataclass, field
from fractions import Fraction as F
from xml.sax.saxutils import escape
import xml.etree.ElementTree as ET

STEPS = 'cdefgab'
SEMI = [0, 2, 4, 5, 7, 9, 11]
ALTER = {'': 0, '#': 1, '##': 2, 'x': 2, 'b': -1, 'bb': -2}
ALTER_NAME = {0: '', 1: '#', 2: 'x', -1: 'b', -2: 'bb'}
TYPES = {1: 'whole', 2: 'half', 4: 'quarter', 8: 'eighth', 16: '16th', 32: '32nd', 64: '64th'}
TYPE_BASE = {v: k for k, v in TYPES.items()}
DYNAMICS = ['pppp', 'ppp', 'pp', 'p', 'mp', 'mf', 'f', 'ff', 'fff', 'ffff', 'sf', 'sfz', 'fz', 'fp', 'sfp', 'rf', 'rfz']
OTTAVA = {'8va': ('down', 8), '8vb': ('up', 8), '15ma': ('down', 15), '15mb': ('up', 15)}
CLEFS = {'G': ('G', 2), 'F': ('F', 4), 'C3': ('C', 3), 'C4': ('C', 4)}
JUMPS = {'segno': 'segno', 'coda': 'coda', 'tocoda': 'tocoda', 'dc': 'dacapo', 'ds': 'dalsegno', 'fine': 'fine'}


@dataclass
class Pitch:
    step: int  # 0..6 对应 c..b
    alter: int
    octave: int
    tie: bool = False  # 连到后面同音高的音
    tied: bool = False  # 从前面的音连来
    shown: str = None  # 谱面上要画的升降号（sharp、flat、natural …），不用画就是 None

    @property
    def midi(self):
        return (self.octave + 1) * 12 + SEMI[self.step] + self.alter

    def name(self):
        return f'{STEPS[self.step]}{ALTER_NAME[self.alter]}{self.octave}'


@dataclass
class Event:
    kind: str  # note / rest / spacer
    pitches: list = field(default_factory=list)
    base: int = 4  # 记谱时值的分母；0 表示整小节休止
    dots: int = 0
    tuplet: tuple = None  # (实际个数, 占用个数)
    grace: bool = False
    stem: str = None  # up / down
    staff: int = None  # 显示在别的谱表时才填
    beam: str = None  # begin / continue / end
    start: F = F(0)
    dur: F = F(0)


@dataclass
class Mark:
    """不属于某个音的记号：力度、踏板、八度记号、速度、谱号。"""
    kind: str  # dyn / ped / ottava / tempo / clef
    value: str
    at: F
    staff: int


@dataclass
class Voice:
    staff: int
    num: int
    events: list = field(default_factory=list)
    line: int = 0
    total: F = F(0)


@dataclass
class Measure:
    number: int
    line: int = 0
    flags: list = field(default_factory=list)
    time: tuple = None  # 从这一小节起换拍号
    sig: tuple = (4, 4)  # 这一小节实际的拍号
    key: int = None
    voices: list = field(default_factory=list)
    marks: list = field(default_factory=list)
    length: F = F(4)
    pickup: bool = False


@dataclass
class Score:
    meta: dict = field(default_factory=dict)
    measures: list = field(default_factory=list)
    staves: int = 2


class Problems(list):
    """编译时发现的问题。error 必须改，warn 值得看一眼。"""

    def add(self, level, line, measure, msg):
        self.append((level, line, measure, msg))

    def errors(self):
        return [p for p in self if p[0] == 'error']

    def report(self):
        return '\n'.join(
            f'{"错误" if lv == "error" else "提示"}  第 {ln} 行{f"（第 {m} 小节）" if m else ""}：{msg}'
            for lv, ln, m, msg in self)


def note_value(base, dots, tuplet=None):
    """记谱时值换成四分音符的个数。"""
    v = F(4, base)
    v = v * (2 - F(1, 2 ** dots))
    if tuplet:
        v = v * tuplet[1] / tuplet[0]
    return v


def frac(s):
    return F(s) if '/' in s else F(s).limit_denominator(960)


# ---------------------------------------------------------------- 读谱文

_TOKEN = re.compile(r'''
    \s+
  | (?P<dir>![^\s]+)
  | (?P<chord><[^>]*>)(?P<csfx>[^\s\[\]{}()<>]*)
  | (?P<tup>\((?P<ta>\d+)(?::(?P<tn>\d+))?)
  | (?P<open>[\[{])
  | (?P<close>[\]})])
  | (?P<word>[^\s\[\]{}()<>!]+)
''', re.X)
_PITCH = re.compile(r'^([a-g])(##|x|#|bb|b)?(-?\d)(~?)$')
_SFX = re.compile(r'^(?:/(\d+)(\.*))?((?:~|\^|_|@[12])*)$')
_WORD = re.compile(r'^([a-g](?:##|x|#|bb|b)?-?\d|r|s|R)(.*)$')
_DIR = re.compile(r'^!(?P<name>[^=@]+)(?:=(?P<val>[^@]+))?(?:@(?P<at>[\d./]+))?$')
_LABEL = re.compile(r'^(RH|LH)([1-4]?)(\*?)$')


def parse(text):
    """谱文 → (Score, Problems)。格式问题都记进 Problems，不抛异常。"""
    sc, pr = Score(), Problems()
    cur = None
    time, expect = (4, 4), 1
    for ln, raw in enumerate(text.splitlines(), 1):
        # 升号也是 #：只有行首或空白后面的 # 才是注释
        line = re.sub(r'(^|\s)#.*$', '', raw).rstrip()
        if not line.strip():
            continue
        m = re.match(r'^\s*m(\d+)\b(.*)$', line)
        if m:
            cur = Measure(int(m.group(1)), ln, m.group(2).split())
            if cur.number != expect:
                pr.add('error', ln, cur.number, f'小节号应该是 {expect}，写的是 {cur.number}（漏了或重复了小节）')
            expect = cur.number + 1
            cur.pickup = 'pickup' in cur.flags
            cur.sig = time
            sc.measures.append(cur)
            continue
        if ':' not in line:
            pr.add('error', ln, cur and cur.number, f'看不懂这一行：{line.strip()}')
            continue
        key, val = (x.strip() for x in line.split(':', 1))
        if cur is None:
            sc.meta[key] = val
            if key == 'time':
                time = _time(val, ln, pr) or time
            if key == 'staves':
                sc.staves = 1 if val == '1' else 2
            continue
        if key == 'time':
            t = _time(val, ln, pr)
            if t:
                cur.time, time = t, t
                cur.sig = t
            continue
        if key == 'key':
            cur.key = _int(val, ln, pr)
            continue
        lab = _LABEL.match(key)
        if not lab:
            pr.add('error', ln, cur.number, f'声部标签只能是 RH、RH2、LH、LH2、RH*、LH* 这类，写的是 {key}')
            continue
        staff = 1 if lab.group(1) == 'RH' else 2
        if staff > sc.staves:
            pr.add('error', ln, cur.number, '只有一个谱表的乐谱里不能写 LH')
            continue
        length = F(4 * cur.sig[0], cur.sig[1])
        cur.length = length
        if lab.group(3):
            _lane(val, ln, cur, staff, pr)
            continue
        num = int(lab.group(2) or 1)
        if any(v.staff == staff and v.num == num for v in cur.voices):
            pr.add('error', ln, cur.number, f'{key} 在这一小节里写了两次')
            continue
        v = Voice(staff, num, line=ln)
        _voice(val, ln, cur, v, length, pr)
        cur.voices.append(v)
    for m in sc.measures:
        m.length = F(4 * m.sig[0], m.sig[1])
    _check(sc, pr)
    return sc, pr


def _time(val, ln, pr):
    m = re.match(r'^(\d+)\s*/\s*(\d+)$', val)
    if not m or int(m.group(2)) not in (1, 2, 4, 8, 16, 32):
        pr.add('error', ln, None, f'拍号要写成 4/4 这样，写的是 {val}')
        return None
    return int(m.group(1)), int(m.group(2))


def _int(val, ln, pr):
    try:
        return int(val)
    except ValueError:
        pr.add('error', ln, None, f'这里要一个整数，写的是 {val}')
        return 0


def _pitch(s):
    m = _PITCH.match(s)
    if not m:
        return None
    return Pitch(STEPS.index(m.group(1)), ALTER[m.group(2) or ''], int(m.group(3)), tie=bool(m.group(4)))


def _mark(tok, ln, cur, staff, at, pr):
    m = _DIR.match(tok)
    if not m:
        pr.add('error', ln, cur.number, f'看不懂记号 {tok}')
        return
    name, val = m.group('name'), m.group('val')
    if m.group('at') is not None:
        try:
            at = frac(m.group('at'))
        except (ValueError, ZeroDivisionError):
            pr.add('error', ln, cur.number, f'{tok} 的位置写得不对，要像 @0、@3.5 或 @7/2')
            return
    if at is None:
        pr.add('error', ln, cur.number, f'{tok} 要用 @拍数 写明位置')
        return
    if name in DYNAMICS:
        kind, value = 'dyn', name
    elif name in ('ped', '*', '*ped'):
        kind, value = 'ped', {'ped': 'start', '*': 'stop', '*ped': 'change'}[name]
    elif name[:-1] in OTTAVA and name[-1] in '()':
        kind, value = 'ottava', name
    elif name == 'tempo' and val:
        try:
            float(val)
        except ValueError:
            pr.add('error', ln, cur.number, f'速度要写成 !tempo=72，写的是 {tok}')
            return
        kind, value = 'tempo', val
    elif name == 'clef' and val in CLEFS:
        kind, value = 'clef', val
    else:
        pr.add('error', ln, cur.number, f'不认识的记号 {tok}')
        return
    cur.marks.append(Mark(kind, value, at, staff))


def _lane(text, ln, cur, staff, pr):
    for tok in text.split():
        if not tok.startswith('!'):
            pr.add('error', ln, cur.number, f'带 * 的行只能写 ! 开头的记号，写的是 {tok}')
            continue
        _mark(tok, ln, cur, staff, None, pr)


def _voice(text, ln, cur, v, length, pr):
    at, last, glast = F(0), None, (8, 0)
    beam, grace, tup = None, False, None
    pos = 0
    while pos < len(text):
        m = _TOKEN.match(text, pos)
        if not m:
            pr.add('error', ln, cur.number, f'看不懂：{text[pos:pos + 12]}')
            return
        pos = m.end()
        if m.lastgroup is None:
            continue
        if m.group('dir'):
            _mark(m.group('dir'), ln, cur, v.staff, at, pr)
        elif m.group('tup'):
            a = int(m.group('ta'))
            n = int(m.group('tn')) if m.group('tn') else {2: 3, 3: 2, 4: 3, 5: 4, 6: 4, 7: 4, 9: 8}.get(a)
            if not n or tup:
                pr.add('error', ln, cur.number, '连音要写成 (3:2 … )，且不能嵌套')
            else:
                tup = (a, n)
        elif m.group('open') == '[':
            if beam is not None:
                pr.add('error', ln, cur.number, '符杠的 [ 没有先用 ] 关上')
            beam = []
        elif m.group('open') == '{':
            grace = True
        elif m.group('close') == ']':
            if beam is None:
                pr.add('error', ln, cur.number, '多了一个 ]')
            else:
                _beam(beam)
            beam = None
        elif m.group('close') == '}':
            grace = False
        elif m.group('close') == ')':
            if not tup:
                pr.add('error', ln, cur.number, '多了一个 )')
            tup = None
        else:
            if m.group('chord'):
                body, sfx = m.group('chord')[1:-1].split(), m.group('csfx')
                pitches = [_pitch(p) for p in body]
                if not body or None in pitches:
                    pr.add('error', ln, cur.number, f'和弦里有看不懂的音：{m.group("chord")}')
                    continue
                kind = 'note'
            else:
                w = _WORD.match(m.group('word'))
                if not w:
                    pr.add('error', ln, cur.number, f'看不懂：{m.group("word")}')
                    continue
                head, sfx = w.group(1), w.group(2)
                kind = {'r': 'rest', 'R': 'rest', 's': 'spacer'}.get(head, 'note')
                pitches = [_pitch(head)] if kind == 'note' else []
            s = _SFX.match(sfx)
            if not s:
                pr.add('error', ln, cur.number, f'时值或后缀写得不对：{m.group(0).strip()}')
                continue
            ev = Event(kind, pitches, grace=grace, start=at)
            if not m.group('chord') and m.group('word')[0] == 'R':
                ev.base, ev.dur = 0, length
            else:
                if s.group(1):
                    base, dots = int(s.group(1)), len(s.group(2))
                    if base not in TYPES:
                        pr.add('error', ln, cur.number, f'没有 /{base} 这种时值，只能是 1 2 4 8 16 32 64')
                        continue
                    if grace:
                        glast = (base, dots)
                    else:
                        last = (base, dots)
                if grace:
                    ev.base, ev.dots = glast
                elif not last:
                    pr.add('error', ln, cur.number, '一行里第一个音必须写时值，比如 c4/8')
                    continue
                else:
                    ev.base, ev.dots = last
                    ev.tuplet = tup
                    ev.dur = note_value(ev.base, ev.dots, tup)
            flags = s.group(3)
            if '~' in flags:
                for p in ev.pitches:
                    p.tie = True
            ev.stem = 'up' if '^' in flags else 'down' if '_' in flags else None
            if '@' in flags:
                ev.staff = int(flags[flags.index('@') + 1])
            if grace and kind != 'note':
                pr.add('error', ln, cur.number, '倚音的花括号里只能写音符')
                continue
            v.events.append(ev)
            if beam is not None and kind == 'note' and not grace:
                beam.append(ev)
            at += ev.dur
    if beam is not None:
        pr.add('error', ln, cur.number, '符杠的 [ 没有关上')
    if tup:
        pr.add('error', ln, cur.number, '连音的 ( 没有关上')
    if grace:
        pr.add('error', ln, cur.number, '倚音的 { 没有关上')
    v.total = at


def _beam(evs):
    for i, e in enumerate(evs):
        if len(evs) > 1:
            e.beam = 'begin' if i == 0 else 'end' if i == len(evs) - 1 else 'continue'


def _check(sc, pr):
    """小节时值、延音线、音域。"""
    if not sc.measures:
        pr.add('error', 0, None, '没有任何小节')
        return
    for m in sc.measures:
        if not m.voices:
            pr.add('warn', m.line, m.number, '这一小节没有写任何声部，会按整小节休止处理')
        if m.pickup:
            # 只写了一个 R 的声部没有自己的长度，跟着别的声部走
            idle = [v for v in m.voices if len(v.events) == 1 and v.events[0].kind == 'rest' and not v.events[0].base]
            totals = {v.total for v in m.voices if v not in idle} or {v.total for v in m.voices}
            if len(totals) > 1:
                pr.add('error', m.line, m.number, '不完整小节里各声部的长度也要一致：' + '、'.join(
                    f'{_label(v)}={_beats(v.total)}' for v in m.voices))
            elif totals:
                m.length = totals.pop()
                for v in idle:
                    v.events[0].dur = v.total = m.length
        else:
            for v in m.voices:
                if v.total != m.length:
                    pr.add('error', v.line, m.number,
                           f'{_label(v)} 的时值加起来是 {_beats(v.total)} 拍，这一小节应该是 {_beats(m.length)} 拍'
                           f'（{"少" if v.total < m.length else "多"}了 {_beats(abs(v.total - m.length))} 拍）')
        for mk in m.marks:
            if mk.at < 0 or mk.at > m.length:
                pr.add('error', m.line, m.number, f'记号 {mk.value} 的位置 {_beats(mk.at)} 超出了小节')
        for v in m.voices:
            for e in v.events:
                for p in e.pitches:
                    if not 21 <= p.midi <= 108:
                        pr.add('warn', v.line, m.number, f'{p.name()} 超出了 88 键的范围')
    _ties(sc, pr)
    _form(sc, pr)
    _pedals(sc, pr)
    for staff in range(1, sc.staves + 1):
        opened = None
        for m in sc.measures:
            for mk in sorted((x for x in m.marks if x.kind == 'ottava' and x.staff == staff), key=lambda x: x.at):
                if mk.value[-1] == '(':
                    if opened:
                        pr.add('error', m.line, m.number, f'{opened} 还没结束又开始了 {mk.value}')
                    opened = mk.value
                else:
                    if not opened or opened[:-1] != mk.value[:-1]:
                        pr.add('error', m.line, m.number, f'{mk.value} 前面没有对应的开始')
                    opened = None
        if opened:
            pr.add('error', sc.measures[-1].line, None, f'{opened} 到曲终都没有结束')


def _form(sc, pr):
    """反复、房子、跳转配不配得上。这些标记漏一个不影响任何小节的时值，只会让演奏顺序悄悄错掉，所以单独查。"""
    known = {'pickup', '|:', ']', *JUMPS}
    has = lambda name: [m for m in sc.measures if name in m.flags]
    for m in sc.measures:
        for f in m.flags:
            if f not in known and not _is_volta(f) and not re.match(r'^:\|(x\d+)?$', f):
                pr.add('error', m.line, m.number, f'小节号后面的 {f} 不认识（能写的有 pickup |: :| :|x3 [1 [2 ] segno coda tocoda dc ds fine）')
    for m in has('ds'):
        if not has('segno'):
            pr.add('warn', m.line, m.number, '这里写了 ds（D.S.），全曲却没有 segno：找一找 𝄋 记号画在哪个小节')
    for m in has('tocoda'):
        if not any(c.number > m.number for c in has('coda')):
            pr.add('warn', m.line, m.number, '这里写了 tocoda，后面却没有 coda：找一找 𝄌 记号画在哪个小节')
        if not has('ds') and not has('dc'):
            pr.add('warn', m.line, m.number, '这里写了 tocoda，全曲却没有 dc 或 ds：To Coda 要在 D.C. / D.S. 之后才起作用')
    for m in has('fine'):
        if not has('ds') and not has('dc'):
            pr.add('warn', m.line, m.number, '这里写了 fine，全曲却没有 dc 或 ds：Fine 要在 D.C. / D.S. 之后才起作用')
    for name in ('segno', 'coda'):
        if has(name) and not has({'segno': 'ds', 'coda': 'tocoda'}[name]):
            pr.add('warn', has(name)[0].line, has(name)[0].number,
                   f'这里写了 {name}，全曲却没有 {"ds" if name == "segno" else "tocoda"}：找一找对应的文字在哪个小节')
    ends = _voltas(sc)
    before = None  # 前一个房子：(编号, 结束的小节下标)
    for i, m in enumerate(sc.measures):
        nums = next(([int(x) for x in f[1:].split(',') if x] for f in m.flags if _is_volta(f)), None)
        if not nums:
            continue
        end = next(k for k in sorted(ends) if k >= i)
        if 1 in nums and ends[end][1] != 'stop':
            pr.add('warn', m.line, m.number, '第一房子后面没有找到反复结束记号 :|（它通常画在第一房子最后一小节的右端）')
        if min(nums) > 1 and (before is None or before[1] != i - 1 or min(nums) - 1 not in before[0]):
            pr.add('warn', m.line, m.number, f'这里是第 {min(nums)} 房子，它前面应该紧挨着第 {min(nums) - 1} 房子，却没有找到')
        before = (nums, end)


def _pedals(sc, pr):
    """踏板的踩下和抬起配不配得上。配不上不算错（有的谱子最后一个踏板就是不画抬起），但多半是漏抄了一个。"""
    down = None  # 还踩着的那个踏板是第几小节踩下的
    for m in sc.measures:
        for mk in sorted((k for k in m.marks if k.kind == 'ped'), key=lambda k: (k.at, _mark_order(k))):
            if mk.value == 'start' and down is not None:
                pr.add('warn', m.line, m.number, f'这里踩踏板（!ped）的时候，第 {down} 小节踩下的还没有抬起：漏了 !*，或者这里该写 !*ped')
            if mk.value != 'start' and down is None:
                pr.add('warn', m.line, m.number, f'这里{"抬起" if mk.value == "stop" else "换"}踏板，前面却没有踩下：漏了 !ped')
            down = None if mk.value == 'stop' else m.number
    if down is not None:
        pr.add('warn', sc.measures[-1].line, None, f'第 {down} 小节踩下的踏板到曲终都没有抬起')


def playback_order(sc):
    """按反复、房子和跳转展开之后，依次演奏哪些小节（下标）。

    规则照抄 Staveflow 导入时用的那一套（src/score.rs 的 playback_order），所以这里数出来的小节数
    应当和 Staveflow 报的一样。D.C. / D.S. 之后不再反复，房子直接走最后一个。
    """
    ends = _voltas(sc)
    info, cur = [], []
    for i, m in enumerate(sc.measures):
        for f in m.flags:
            if _is_volta(f):
                cur = [int(x) for x in f[1:].split(',') if x]
        back = next((re.match(r'^:\|(?:x(\d+))?$', f) for f in m.flags if f.startswith(':|')), None)
        info.append((list(cur), set(m.flags), int(back.group(1) or 2) if back else None))
        if i in ends:
            cur = []
    count = len(info)

    def later(i, num):  # 同一组连续的房子里，后面还有没有编号 num 的
        for endings, _, _ in info[i + 1:]:
            if not endings:
                return False
            if num in endings:
                return True
        return False

    out = []
    i, turn, start = 0, 1, 0
    in_ending = jumped = False
    while i < count and len(out) < 20000:
        endings, flags, back = info[i]
        if in_ending and not endings:
            turn, start = 1, i
        in_ending = bool(endings)
        if '|:' in flags and start != i:
            start, turn = i, 1
        if in_ending and ((1 in endings and later(i, 2)) if jumped else turn not in endings):
            i += 1
            continue
        out.append(i)
        if jumped:
            if 'fine' in flags:
                break
            coda = next((c for c in range(i + 1, count) if 'coda' in info[c][1]), None) if 'tocoda' in flags else None
            i = coda if coda is not None else i + 1
            continue
        if back is not None:
            if in_ending:
                again = turn == 1 and 1 in endings or turn + 1 in endings or later(i, turn + 1)
            else:
                again = turn < back
            if again:
                turn += 1
                i = start
                in_ending = False
                continue
            turn, start = 1, i + 1
        if 'dc' in flags or 'ds' in flags:
            jumped = True
            i = next((k for k, x in enumerate(info) if 'segno' in x[1]), 0) if 'ds' in flags else 0
            in_ending = False
            continue
        i += 1
    return out


def ottavas(sc):
    """每个八度记号盖住的音：[(记号, 谱表, 起点小节号, 起点拍, 终点小节号, 终点拍, [音名])]。

    音高写的是实际发声的高度，编译器看不出八度有没有算错，只能把盖住的音列出来给人核对。
    """
    spans = []
    for staff in range(1, sc.staves + 1):
        opened, t0 = None, F(0)
        for m in sc.measures:
            for mk in sorted((x for x in m.marks if x.kind == 'ottava' and x.staff == staff),
                             key=lambda k: (k.at, _mark_order(k))):
                if mk.value[-1] == '(':
                    opened = [mk.value[:-1], staff, m.number, mk.at, t0 + mk.at]
                elif opened:
                    spans.append((*opened, m.number, mk.at, t0 + mk.at))
                    opened = None
            t0 += m.length
    out = []
    for name, staff, m0, at0, start, m1, at1, end in spans:
        covered, t0 = [], F(0)
        for m in sc.measures:
            for v in sorted(m.voices, key=lambda v: (v.staff, v.num)):
                for e in v.events:
                    if e.kind == 'note' and (e.staff or v.staff) == staff and start <= t0 + e.start < end:
                        covered.append((t0 + e.start, e.grace is False, sorted(e.pitches, key=lambda p: p.midi)))
            t0 += m.length
        covered.sort(key=lambda c: c[:2])
        names = ['<' + ' '.join(p.name() for p in ps) + '>' if len(ps) > 1 else ps[0].name() for _, _, ps in covered]
        out.append((name, staff, m0, at0, m1, at1, names))
    return out


def _label(v):
    return ('RH' if v.staff == 1 else 'LH') + (str(v.num) if v.num > 1 else '')


def _beats(x):
    return str(x.numerator) if x.denominator == 1 else f'{float(x):g}'


def _ties(sc, pr):
    """给每条延音线找到落点，找不到的提示出来。"""
    notes, t0 = [], F(0)
    for m in sc.measures:
        for v in m.voices:
            for e in v.events:
                if e.kind == 'note' and not e.grace:
                    for p in e.pitches:
                        notes.append((t0 + e.start, t0 + e.start + e.dur, p, e.staff or v.staff, v, m))
        t0 += m.length
    by_start = {}
    for n in notes:
        by_start.setdefault((n[0], n[2].midi), []).append(n)
    for start, end, p, staff, v, m in notes:
        if not p.tie:
            continue
        cands = by_start.get((end, p.midi), [])
        cands = [c for c in cands if not c[2].tied]
        if not cands:
            pr.add('warn', v.line, m.number, f'{p.name()} 的延音线后面没有接上同一个音（删掉 ~，或检查后面那个音）')
            p.tie = False
            continue
        best = min(cands, key=lambda c: (c[3] != staff, c[4].num != v.num))
        best[2].tied = True


# ---------------------------------------------------------------- 写 MusicXML

def divisions(sc):
    d = 1
    for m in sc.measures:
        for x in [m.length] + [mk.at for mk in m.marks] + [e.dur for v in m.voices for e in v.events]:
            d = d * x.denominator // math.gcd(d, x.denominator)
    return d


SHARPS, FLATS = [3, 0, 4, 1, 5, 2, 6], [6, 2, 5, 1, 4, 0, 3]  # 调号里升号、降号出现的先后（音级）
ACCIDENTAL = {0: 'natural', 1: 'sharp', -1: 'flat', 2: 'double-sharp', -2: 'flat-flat'}


def _accidentals(sc):
    """给每个音标上谱面要不要画升降号。Staveflow 自己会算，别的软件（看谱、排版）要靠这个。

    规则是通常的记谱规则：调号管全曲，临时记号管到本小节结束、只管同一个谱表上同一高度的音；
    延音线连过来的音不重画。
    """
    key = int(sc.meta.get('key', 0) or 0)
    for m in sc.measures:
        if m.key is not None:
            key = m.key
        base = {st: (1 if st in SHARPS[:max(key, 0)] else -1 if st in FLATS[:max(-key, 0)] else 0) for st in range(7)}
        seen = {}
        events = [(e.start, vi, ei, e, e.staff or v.staff)
                  for vi, v in enumerate(sorted(m.voices, key=lambda v: (v.staff, v.num)))
                  for ei, e in enumerate(v.events) if e.kind == 'note']
        for _, _, _, e, staff in sorted(events, key=lambda x: x[:3]):
            for p in e.pitches:
                p.shown = None
                if p.tied:
                    continue
                where = (staff, p.step, p.octave)
                if p.alter != seen.get(where, base[p.step]):
                    p.shown = ACCIDENTAL[p.alter]
                seen[where] = p.alter


def _is_volta(flag):
    return re.match(r'^\[[\d,]+$', flag)


def _voltas(sc):
    """每个房子在哪个小节结束：{小节下标: (房子编号, 'stop' 或 'discontinue')}。

    房子到写了 ] 的小节、反复结束记号、或者下一个房子的前一小节为止。这些都没有的（最后一个房子、没写 ]）
    只管它开始的那一小节：括号敞着不封口的话，Staveflow 会把后面所有小节都当成房子里的，后面的反复就不灵了。
    """
    ends = {}
    count = len(sc.measures)
    for i, m in enumerate(sc.measures):
        num = next((f[1:] for f in m.flags if _is_volta(f)), None)
        if num is None:
            continue
        end, closed = i, False
        for k in range(i, count):
            flags = sc.measures[k].flags
            if k > i and '|:' in flags:
                break
            back = any(f.startswith(':|') for f in flags)
            if ']' in flags or back or (k + 1 < count and any(_is_volta(f) for f in sc.measures[k + 1].flags)):
                end, closed = k, back or ']' in flags
                break
        ends[end] = (num, 'stop' if closed else 'discontinue')
    return ends


def to_musicxml(sc):
    div = divisions(sc)
    meta = sc.meta
    _accidentals(sc)
    volta_end = _voltas(sc)
    o = ['<?xml version="1.0" encoding="UTF-8"?>',
         '<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" '
         '"http://www.musicxml.org/dtds/partwise.dtd">',
         '<score-partwise version="4.0">']
    if meta.get('title'):
        o.append(f'<work><work-title>{escape(meta["title"])}</work-title></work>')
    o.append('<identification>')
    for k in ('composer', 'arranger', 'lyricist'):
        if meta.get(k):
            o.append(f'<creator type="{k}">{escape(meta[k])}</creator>')
    if meta.get('rights'):
        o.append(f'<rights>{escape(meta["rights"])}</rights>')
    o.append('<encoding><software>Staveflow pdf-to-mxl</software></encoding>')
    if meta.get('source'):
        o.append(f'<source>{escape(meta["source"])}</source>')
    o.append('</identification>')
    o.append('<part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>')
    o.append('<part id="P1">')
    key = int(meta.get('key', 0) or 0)
    time = None
    for i, m in enumerate(sc.measures):
        o.append(f'<measure number="{m.number}">')
        attrs = []
        if i == 0:
            attrs.append(f'<divisions>{div}</divisions>')
        if i == 0 or m.key is not None:
            key = m.key if m.key is not None else key
            attrs.append(f'<key><fifths>{key}</fifths></key>')
        if m.sig != time:
            time = m.sig
            attrs.append(f'<time><beats>{time[0]}</beats><beat-type>{time[1]}</beat-type></time>')
        if i == 0:
            if sc.staves == 2:
                attrs.append('<staves>2</staves>')
            clefs = meta.get('clefs', 'G F' if sc.staves == 2 else 'G').split()
            for s, c in enumerate(clefs[:sc.staves], 1):
                sign, line = CLEFS.get(c, CLEFS['G'])
                attrs.append(f'<clef number="{s}"><sign>{sign}</sign><line>{line}</line></clef>')
        if attrs:
            o.append('<attributes>' + ''.join(attrs) + '</attributes>')
        left = ''
        if '|:' in m.flags:
            left += '<bar-style>heavy-light</bar-style>'
        for f in m.flags:
            if _is_volta(f):
                left += f'<ending number="{f[1:]}" type="start"/>'
        if '|:' in m.flags:
            left += '<repeat direction="forward"/>'
        if left:
            o.append(f'<barline location="left">{left}</barline>')
        marks = sorted(m.marks, key=lambda k: (k.at, _mark_order(k)))
        if i == 0 and meta.get('tempo') and not any(k.kind == 'tempo' and k.at == 0 for k in marks):
            marks.insert(0, Mark('tempo', meta['tempo'], F(0), 1))
        for f in m.flags:
            if f in ('segno', 'coda'):
                o.append(f'<direction placement="above"><direction-type><{f}/></direction-type>'
                         f'<sound {f}="{f}"/></direction>')
        first = True
        for mk in [k for k in marks if k.at == 0]:
            o.append(_mark_xml(mk, meta if first else {}))
            first = False
        voices = sorted(m.voices, key=lambda v: (v.staff, v.num))
        for s in range(1, sc.staves + 1):
            if not any(v.staff == s for v in voices):
                rest = Voice(s, 1, [Event('rest', base=0, dur=m.length)])
                rest.total = m.length
                voices.append(rest)
        voices.sort(key=lambda v: (v.staff, v.num))
        crowded = {s for s in (1, 2)
                   if sum(1 for v in voices if v.staff == s and any(e.kind == 'note' for e in v.events)) > 1}
        at = F(0)
        for v in voices:
            if at:
                o.append(f'<backup><duration>{at * div}</duration></backup>')
            at = F(0)
            for e in v.events:
                stem = e.stem or (('up' if v.num % 2 else 'down') if v.staff in crowded else None)
                o.extend(_event_xml(e, v, stem, div, m))
                at += e.dur
        rest = [k for k in marks if k.at > 0]
        if rest:
            if at:
                o.append(f'<backup><duration>{at * div}</duration></backup>')
            at = F(0)
            for mk in rest:
                if mk.at > at:
                    o.append(f'<forward><duration>{(mk.at - at) * div}</duration></forward>')
                    at = mk.at
                o.append(_mark_xml(mk, {}))
        for f in m.flags:
            if f in ('tocoda', 'dc', 'ds', 'fine'):
                target = {'ds': 'segno', 'tocoda': 'coda'}.get(f, 'yes')
                o.append(f'<direction placement="above"><direction-type><words>{_JUMP_WORDS[f]}</words>'
                         f'</direction-type><sound {JUMPS[f]}="{target}"/></direction>')
        back = next((re.match(r'^:\|(?:x(\d+))?$', f) for f in m.flags if f.startswith(':|')), None)
        right = ''
        if back or i == len(sc.measures) - 1:
            right += '<bar-style>light-heavy</bar-style>'
        if i in volta_end:
            right += '<ending number="{}" type="{}"/>'.format(*volta_end[i])
        if back:
            times = f' times="{back.group(1)}"' if back.group(1) else ''
            right += f'<repeat direction="backward"{times}/>'
        if right:
            o.append(f'<barline location="right">{right}</barline>')
        o.append('</measure>')
    o.append('</part></score-partwise>')
    return '\n'.join(o) + '\n'


_JUMP_WORDS = {'tocoda': 'To Coda', 'dc': 'D.C.', 'ds': 'D.S.', 'fine': 'Fine'}


def _mark_order(mk):
    # 同一时刻：先松踏板再踩、先结束八度记号再开始
    if mk.kind == 'ped':
        return {'stop': 0, 'change': 1, 'start': 2}[mk.value]
    if mk.kind == 'ottava':
        return 0 if mk.value[-1] == ')' else 2
    return 1


def _mark_xml(mk, meta):
    staff = f'<staff>{mk.staff}</staff>'
    if mk.kind == 'dyn':
        return (f'<direction placement="below"><direction-type><dynamics><{mk.value}/></dynamics>'
                f'</direction-type>{staff}</direction>')
    if mk.kind == 'ped':
        return (f'<direction placement="below"><direction-type><pedal type="{mk.value}" line="yes"/>'
                f'</direction-type>{staff}</direction>')
    if mk.kind == 'ottava':
        kind, size = OTTAVA[mk.value[:-1]]
        if mk.value[-1] == ')':
            kind = 'stop'
        return (f'<direction placement="{"above" if "a" in mk.value else "below"}"><direction-type>'
                f'<octave-shift type="{kind}" size="{size}" number="1"/></direction-type>{staff}</direction>')
    if mk.kind == 'tempo':
        words, bpm = meta.get('tempo-text'), f'{float(mk.value):g}'
        dt = (f'<words font-weight="bold">{escape(words)}</words>' if words
              else f'<metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome>')
        return (f'<direction placement="above"><direction-type>{dt}</direction-type>{staff}'
                f'<sound tempo="{bpm}"/></direction>')
    if mk.kind == 'clef':
        sign, line = CLEFS[mk.value]
        return f'<attributes><clef number="{mk.staff}"><sign>{sign}</sign><line>{line}</line></clef></attributes>'
    raise ValueError(mk.kind)


def _event_xml(e, v, stem, div, m):
    voice = (v.staff - 1) * 4 + v.num
    staff = e.staff or v.staff
    if e.kind == 'spacer':
        return [f'<forward><duration>{e.dur * div}</duration></forward>']
    tail, tuplet = f'<voice>{voice}</voice>', ''
    if e.base:
        tail += f'<type>{TYPES[e.base]}</type>' + '<dot/>' * e.dots
    if e.tuplet:
        tuplet = (f'<time-modification><actual-notes>{e.tuplet[0]}</actual-notes>'
                  f'<normal-notes>{e.tuplet[1]}</normal-notes></time-modification>')
    dur = '' if e.grace else f'<duration>{e.dur * div}</duration>'
    if e.kind == 'rest':
        rest = '<rest/>' if e.base else '<rest measure="yes"/>'
        return [f'<note>{rest}{dur}{tail}{tuplet}<staff>{staff}</staff></note>']
    out = []
    for i, p in enumerate(sorted(e.pitches, key=lambda p: p.midi)):
        x = '<note>'
        if e.grace:
            x += '<grace/>'
        if i:
            x += '<chord/>'
        x += f'<pitch><step>{STEPS[p.step].upper()}</step>'
        if p.alter:
            x += f'<alter>{p.alter}</alter>'
        x += f'<octave>{p.octave}</octave></pitch>{dur}'
        ties = [t for t, on in (('stop', p.tied), ('start', p.tie)) if on]
        x += ''.join(f'<tie type="{t}"/>' for t in ties)
        x += tail + (f'<accidental>{p.shown}</accidental>' if p.shown else '') + tuplet
        if stem:
            x += f'<stem>{stem}</stem>'
        x += f'<staff>{staff}</staff>'
        if e.beam:
            x += f'<beam number="1">{e.beam}</beam>'
        if ties:
            x += '<notations>' + ''.join(f'<tied type="{t}"/>' for t in ties) + '</notations>'
        out.append(x + '</note>')
    return out


def write(sc, path):
    """按扩展名写 .musicxml 或 .mxl。"""
    xml = to_musicxml(sc)
    if str(path).endswith('.mxl'):
        with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
            z.writestr(zipfile.ZipInfo('mimetype'), 'application/vnd.recordare.musicxml')
            z.writestr('META-INF/container.xml',
                       '<?xml version="1.0" encoding="UTF-8"?>\n<container><rootfiles>'
                       '<rootfile full-path="score.musicxml" media-type="application/vnd.recordare.musicxml+xml"/>'
                       '</rootfiles></container>\n')
            z.writestr('score.musicxml', xml)
    else:
        with open(path, 'w', encoding='utf-8') as f:
            f.write(xml)


# ---------------------------------------------------------------- 写谱文

def dur_text(e):
    return f'/{e.base}' + '.' * e.dots


def event_text(e, explicit=True):
    if e.kind == 'rest':
        s = 'R' if not e.base else 'r' + dur_text(e)
    elif e.kind == 'spacer':
        s = 's' + dur_text(e)
    elif len(e.pitches) == 1:
        p = e.pitches[0]
        s = p.name() + dur_text(e) + ('~' if p.tie else '')
    else:
        ps = sorted(e.pitches, key=lambda p: p.midi)
        every = all(p.tie for p in ps)
        s = '<' + ' '.join(p.name() + ('~' if p.tie and not every else '') for p in ps) + '>' + dur_text(e)
        s += '~' if every else ''
    if e.kind == 'note':
        s += {'up': '^', 'down': '_'}.get(e.stem, '') if explicit else ''
        s += f'@{e.staff}' if e.staff else ''
    return s


def voice_text(v, stems=False):
    out, tup, grace = [], None, False
    for e in v.events:
        if grace and not e.grace:
            out[-1] += '}'
            grace = False
        if tup and e.tuplet != tup:
            out.append(')')
            tup = None
        if e.beam == 'begin':
            pre = '['
        else:
            pre = ''
        if e.grace and not grace:
            pre += '{'
            grace = True
        if e.tuplet and not tup:
            out.append(f'({e.tuplet[0]}:{e.tuplet[1]}')
            tup = e.tuplet
        out.append(pre + event_text(e, stems) + (']' if e.beam == 'end' else ''))
    if grace:
        out[-1] += '}'
    if tup:
        out.append(')')
    return ' '.join(out)


def mark_text(mk, with_at=True):
    name = {'dyn': mk.value, 'ottava': mk.value, 'tempo': f'tempo={mk.value}', 'clef': f'clef={mk.value}',
            'ped': {'start': 'ped', 'stop': '*', 'change': '*ped'}.get(mk.value)}[mk.kind]
    return f'!{name}' + (f'@{mk.at}' if with_at else '')


def to_text(sc, stems=False, notes=None):
    """Score → 谱文。notes 是 {小节号: [说明文字]}，写成注释。"""
    o = []
    for k, v in sc.meta.items():
        o.append(f'{k}: {v}')
    time = None
    for m in sc.measures:
        o.append('')
        o.append(' '.join([f'm{m.number}'] + m.flags))
        for n in (notes or {}).get(m.number, []):
            o.append(f'  # {n}')
        if m.time and m.time != time:
            o.append(f'time: {m.time[0]}/{m.time[1]}')
        time = m.time or time
        if m.key is not None:
            o.append(f'key: {m.key}')
        for v in sorted(m.voices, key=lambda v: (v.staff, v.num)):
            o.append(f'{_label(v)}: {voice_text(v, stems)}')
        for s in (1, 2):
            ms = sorted((k for k in m.marks if k.staff == s), key=lambda k: (k.at, _mark_order(k)))
            if ms:
                o.append(f'{"RH" if s == 1 else "LH"}*: ' + ' '.join(mark_text(k) for k in ms))
    return '\n'.join(o) + '\n'


# ---------------------------------------------------------------- 读 MusicXML

@dataclass
class Sound:
    """MusicXML 里的一个音（按写法，延音线未合并）。"""
    measure: int  # 从 0 数的第几个小节
    start: F  # 小节内的位置，四分音符为单位
    dur: F
    midi: int
    staff: int
    voice: int
    tie_start: bool = False
    tie_stop: bool = False
    grace: bool = False
    name: str = ''
    kind: str = ''  # 写成哪种音符：quarter、eighth、16th …


def load_xml(path):
    data = open(path, 'rb').read()
    if data[:2] == b'PK':
        z = zipfile.ZipFile(io.BytesIO(data))
        names = [n for n in z.namelist() if not n.startswith('META-INF') and n.endswith(('.xml', '.musicxml'))]
        try:
            c = ET.fromstring(z.read('META-INF/container.xml'))
            names = [c.find('.//{*}rootfile').get('full-path')]
        except (KeyError, AttributeError, ET.ParseError):
            pass
        data = z.read(names[0])
    return ET.fromstring(data)


def read_notes(path):
    """MusicXML → (音符列表, 记号列表, 每小节长度)。多个声部按小节序号对齐，谱表号顺延。"""
    root = load_xml(path)
    notes, marks, lengths = [], [], []
    base = 0
    for part in root.iter('part'):
        div, staves = 1, 1
        for mi, m in enumerate(part.findall('measure')):
            cur = last = top = F(0)
            for e in m:
                if e.tag == 'attributes':
                    if e.findtext('divisions'):
                        div = int(float(e.findtext('divisions')))
                    if e.findtext('staves'):
                        staves = max(staves, int(e.findtext('staves')))
                elif e.tag == 'backup':
                    cur -= F(int(float(e.findtext('duration'))), div)
                elif e.tag == 'forward':
                    cur += F(int(float(e.findtext('duration'))), div)
                elif e.tag == 'direction':
                    st = int(e.findtext('staff') or 1) + base
                    for d in e.iter():
                        if d.tag == 'pedal':
                            marks.append((mi, cur, st, 'ped', d.get('type')))
                        elif d.tag == 'octave-shift':
                            marks.append((mi, cur, st, 'ottava', f'{d.get("type")}{d.get("size", "8")}'))
                        elif d.tag == 'dynamics' and len(d):
                            marks.append((mi, cur, st, 'dyn', d[0].tag))
                        elif d.tag == 'sound' and d.get('tempo'):
                            marks.append((mi, cur, st, 'tempo', d.get('tempo')))
                elif e.tag == 'note':
                    if e.find('cue') is not None:
                        continue
                    grace = e.find('grace') is not None
                    dur = F(0) if grace else F(int(float(e.findtext('duration') or 0)), div)
                    chord = e.find('chord') is not None
                    start = last if chord else cur
                    if not chord:
                        last = cur
                        cur += dur
                    top = max(top, cur)
                    p = e.find('pitch')
                    if p is None:
                        continue
                    step = STEPS.index(p.findtext('step').lower())
                    alter = int(float(p.findtext('alter') or 0))
                    octave = int(p.findtext('octave'))
                    ties = {t.get('type') for t in e.findall('tie')}
                    notes.append(Sound(mi, start, dur, (octave + 1) * 12 + SEMI[step] + alter,
                                       int(e.findtext('staff') or 1) + base, int(e.findtext('voice') or 1),
                                       'start' in ties, 'stop' in ties, grace,
                                       f'{STEPS[step]}{ALTER_NAME.get(alter, "?")}{octave}',
                                       e.findtext('type') or ''))
            while len(lengths) <= mi:
                lengths.append(F(0))
            lengths[mi] = max(lengths[mi], top)
        base += staves
    return notes, marks, lengths


def read_form(path):
    """MusicXML → (曲头, 每小节的标记)。

    曲头是标题、作者、调号、拍号、速度。标记是决定演奏顺序的那些东西——反复、房子、跳转——加上中途换的调号和拍号，
    写法和谱文里小节号后面的一样（|:、:|、[1、segno、ds……）。音符比较看不出这些，要单独比。
    """
    root = load_xml(path)
    head = {}
    title = root.findtext('work/work-title') or root.findtext('movement-title')
    if title and title.strip():
        head['title'] = title.strip()
    for c in root.iter('creator'):
        if c.get('type') and (c.text or '').strip():
            head.setdefault(c.get('type'), c.text.strip())
    flags = []
    part = root.find('part')
    key = time = None
    for mi, m in enumerate(part.findall('measure') if part is not None else []):
        fs = set()
        for e in m.iter():
            if e.tag == 'attributes':
                k, t = e.findtext('key/fifths'), e.find('time')
                if k is not None and int(k) != key:
                    key = int(k)
                    if mi:
                        fs.add(f'key={key}')
                    else:
                        head['key'] = str(key)
                if t is not None and (t.findtext('beats'), t.findtext('beat-type')) != time:
                    time = (t.findtext('beats'), t.findtext('beat-type'))
                    if mi:
                        fs.add(f'time={time[0]}/{time[1]}')
                    else:
                        head['time'] = f'{time[0]}/{time[1]}'
            elif e.tag == 'ending' and e.get('type') == 'start':
                fs.add('[' + (e.get('number') or '1').replace(' ', ''))
            elif e.tag == 'repeat':
                if e.get('direction') == 'forward':
                    fs.add('|:')
                else:
                    fs.add(':|' + (f'x{e.get("times")}' if e.get('times') not in (None, '2') else ''))
            elif e.tag == 'sound':
                if e.get('tempo') and mi == 0 and 'tempo' not in head:
                    head['tempo'] = f'{float(e.get("tempo")):g}'
                for word, attr in JUMPS.items():
                    if e.get(attr) not in (None, 'no'):
                        fs.add(word)
        flags.append(sorted(fs))
    return head, flags
