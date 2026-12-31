#!/usr/bin/env python3
"""逐个音比较两份转写结果，列出每个小节的差异。

    python3 -I diff.py 甲 乙                 # 谱文 .txt、.musicxml、.mxl 都可以
    python3 -I diff.py 甲 乙第1页 乙第2页      # 乙分成几个文件时按顺序接起来
    python3 -I diff.py 甲 乙 --quiet          # 只要汇总

比较的是实际发声的音：延音线连起来的算一个长音。位置写成谱文里的 @拍数（从小节开头数的四分音符数，从 0 开始）。
倚音按音高配对，再比较写成几分音符。记号（踏板、力度、八度记号）比较种类和位置，小节末尾和下一小节开头算同一处。
反复、房子、跳转（|: :| [1 segno ds ……）和曲头（标题、作者、调号、拍号、速度）也会比较：这些不影响每个小节里的音，
却决定了演奏的顺序和速度。汇总里"甲 N 个音"数的是发声的音，compile.py 数的是音符头，有延音线时前者更少。
两份独立做出来的转写（比如一份读矢量数据、一份看图）互相比较时，有差异的小节就是要回去看谱面的小节。
"""
import collections
import pathlib
import sys
import tempfile
from fractions import Fraction as F

sys.dont_write_bytecode = True  # 不在脚本目录里留 __pycache__
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import stf


def load(path):
    """返回 (音符, 记号, 小节长度, 曲头, 每小节的反复跳转标记)。谱文先在内存里编译。"""
    if str(path).endswith('.txt'):
        sc, pr = stf.parse(pathlib.Path(path).read_text(encoding='utf-8'))
        if pr.errors():
            print(f'注意：{path} 有 {len(pr.errors())} 处编译错误，比较结果只供参考')
        with tempfile.NamedTemporaryFile('w', suffix='.musicxml', encoding='utf-8', delete=False) as f:
            f.write(stf.to_musicxml(sc))
        try:
            return (*stf.read_notes(f.name), *stf.read_form(f.name))
        finally:
            pathlib.Path(f.name).unlink()
    return (*stf.read_notes(path), *stf.read_form(path))


def join(paths):
    notes, marks, lengths, head, flags = [], [], [], {}, []
    for p in paths:
        n, m, l, h, f = load(p)
        for x in n:
            x.measure += len(lengths)
        notes += n
        marks += [(mi + len(lengths), *rest) for mi, *rest in m]
        head = head or h
        flags += [[]] * (len(lengths) - len(flags)) + f
        lengths += l
    # 记在小节末尾的记号和记在下一小节开头的是同一个时刻，统一成后一种写法
    fixed = []
    for mi, at, *rest in marks:
        while mi < len(lengths) - 1 and at >= lengths[mi]:
            at -= lengths[mi]
            mi += 1
        fixed.append((mi, at, *rest))
    return notes, fixed, lengths, head, flags


def sounding(notes):
    """把延音线连起来：被连到的音并进前面那个音。返回 {小节: [(位置, 音高, 时值, 谱表, 是否倚音, 音名, 写法)]}。"""
    out = collections.defaultdict(list)
    open_ties = {}  # 音高 → 还在延续的那个音
    for n in sorted(notes, key=lambda n: (n.measure, n.start, n.midi)):
        if n.grace:
            out[n.measure].append([n.start, n.midi, F(0), n.staff, True, n.name, n.kind])
            continue
        held = open_ties.get(n.midi)
        if n.tie_stop and held is not None:
            held[2] += n.dur
            if not n.tie_start:
                del open_ties[n.midi]
            continue
        rec = [n.start, n.midi, n.dur, n.staff, False, n.name, n.kind]
        out[n.measure].append(rec)
        if n.tie_start:
            open_ties[n.midi] = rec
        else:
            open_ties.pop(n.midi, None)
    return out


def beats(x):
    return str(x.numerator) if x.denominator == 1 else f'{float(x):g}'


def hand(staff):
    return 'RH' if staff == 1 else 'LH'


def main(argv):
    if '--help' in argv or '-h' in argv:
        print(__doc__)
        return
    quiet = '--quiet' in argv
    args = [a for a in argv if not a.startswith('--')]
    if len(args) < 2:
        sys.exit(__doc__)
    a_notes, a_marks, a_len, a_head, a_flags = join(args[:1])
    b_notes, b_marks, b_len, b_head, b_flags = join(args[1:])
    heads = [(k, a_head.get(k), b_head.get(k)) for k in ('title', 'composer', 'arranger', 'lyricist', 'key', 'time', 'tempo')
             if a_head.get(k) != b_head.get(k)]
    for k, x, y in heads:
        print(f'曲头 {k}：甲 {x or "（没有）"}，乙 {y or "（没有）"}')
    a, b = sounding(a_notes), sounding(b_notes)
    count = max(len(a_len), len(b_len))
    if len(a_len) != len(b_len):
        print(f'小节数不同：甲 {len(a_len)}，乙 {len(b_len)}。后面按小节序号对齐比较，错位之后的差异没有意义。')
    tot = collections.Counter()
    clean = set()
    for m in range(count):
        lines = []
        for grace in (False, True):
            xs = [n for n in a.get(m, []) if n[4] == grace]
            ys = [n for n in b.get(m, []) if n[4] == grace]
            key = (lambda n: n[1]) if grace else (lambda n: (n[0], n[1]))
            left = collections.defaultdict(list)
            for n in ys:
                left[key(n)].append(n)
            miss = []
            for n in xs:
                tot['grace_a' if grace else 'a'] += 1
                got = left.get(key(n))
                if not got:
                    miss.append(n)
                    continue
                o = got.pop(0)
                tot['grace_hit' if grace else 'hit'] += 1
                if grace:
                    if o[6] == n[6]:
                        tot['grace_kind'] += 1
                    else:
                        lines.append(f'倚音写法 {hand(n[3])} @{beats(n[0])} {n[5]}：甲 {n[6] or "?"}，乙 {o[6] or "?"}')
                    continue
                if o[2] == n[2]:
                    tot['dur'] += 1
                else:
                    lines.append(f'时值 {hand(n[3])} @{beats(n[0])} {n[5]}：甲 {beats(n[2])} 拍，乙 {beats(o[2])} 拍')
                if o[3] == n[3]:
                    tot['staff'] += 1
                else:
                    lines.append(f'左右手 @{beats(n[0])} {n[5]}：甲在 {hand(n[3])}，乙在 {hand(o[3])}')
            extra = [n for ns in left.values() for n in ns]
            tot['grace_b' if grace else 'b'] += len(ys)
            kind = '倚音' if grace else ''
            for n in miss:
                lines.append(f'只有甲有{kind} {hand(n[3])} @{beats(n[0])} {n[5]}' + ('' if grace else f'（{beats(n[2])} 拍）'))
            for n in extra:
                lines.append(f'只有乙有{kind} {hand(n[3])} @{beats(n[0])} {n[5]}' + ('' if grace else f'（{beats(n[2])} 拍）'))
        pa = collections.Counter(n[1] for n in a.get(m, []) if not n[4])
        pb = collections.Counter(n[1] for n in b.get(m, []) if not n[4])
        tot['pitch'] += sum((pa & pb).values())
        if not lines:
            clean.add(m)
        elif not quiet:
            print(f'第 {m + 1} 小节')
            for l in lines:
                print('  ' + l)
    # 记号只比较种类、所在小节和位置
    ka = collections.Counter((m, at, kind, val) for m, at, st, kind, val in a_marks if kind != 'tempo')
    kb = collections.Counter((m, at, kind, val) for m, at, st, kind, val in b_marks if kind != 'tempo')
    names = {'ped': '踏板', 'dyn': '力度', 'ottava': '八度记号'}
    marks = []
    for kind, label in names.items():
        na = sum(v for k, v in ka.items() if k[2] == kind)
        nb = sum(v for k, v in kb.items() if k[2] == kind)
        same = sum(min(v, kb.get(k, 0)) for k, v in ka.items() if k[2] == kind)
        if na or nb:
            marks.append(f'{label} 甲 {na} 乙 {nb} 一致 {same}')
    marked = set()  # 记号有差异的小节
    for k in sorted(set(ka) | set(kb)):
        if ka.get(k, 0) != kb.get(k, 0):
            marked.add(k[0])
            if not quiet:
                who = '只有甲有' if ka.get(k, 0) > kb.get(k, 0) else '只有乙有'
                print(f'第 {k[0] + 1} 小节  {who}{names.get(k[2], k[2])} {k[3]}（@{beats(k[1])}）')
    # 反复、房子、跳转：决定演奏顺序，音符比较看不出来
    fa = sum(len(a_flags[m]) for m in range(len(a_flags)))
    fb = sum(len(b_flags[m]) for m in range(len(b_flags)))
    same = 0
    for m in range(count):
        x = set(a_flags[m]) if m < len(a_flags) else set()
        y = set(b_flags[m]) if m < len(b_flags) else set()
        same += len(x & y)
        if x != y:
            marked.add(m)
            if not quiet:
                print(f'第 {m + 1} 小节  反复和跳转：甲 {" ".join(sorted(x)) or "（没有）"}，乙 {" ".join(sorted(y)) or "（没有）"}')
    hit, na, nb = tot['hit'], tot['a'], tot['b']
    p, r = (hit / nb if nb else 0), (hit / na if na else 0)
    f1 = 2 * p * r / (p + r) if p + r else 0
    print(f'音符：甲 {na} 个，乙 {nb} 个，位置和音高都相同的 {hit} 个'
          f'（占甲 {r:.1%}，占乙 {p:.1%}，F1 {f1:.1%}）')
    print(f'  其中时值也相同 {tot["dur"]} 个，左右手也相同 {tot["staff"]} 个；'
          f'只有甲有 {na - hit} 个，只有乙有 {nb - hit} 个')
    print(f'  不看位置、只看每小节里有哪些音高：相同 {tot["pitch"]} 个')
    if tot['grace_a'] or tot['grace_b']:
        print(f'倚音：甲 {tot["grace_a"]} 个，乙 {tot["grace_b"]} 个，音高相同 {tot["grace_hit"]} 个，'
              f'其中写法（几分音符）也相同 {tot["grace_kind"]} 个')
    if marks:
        print('记号：' + '；'.join(marks))
    if fa or fb:
        print(f'反复、房子和跳转：甲 {fa} 处，乙 {fb} 处，一致 {same} 处')
    print('曲头：' + ('一致' if not heads else f'{len(heads)} 项不同（见最前面）'))
    print(f'音符完全一致的小节：{len(clean)}/{count}；音符和记号都一致的小节：{len(clean - marked)}/{count}')


if __name__ == '__main__':
    main(sys.argv[1:])
