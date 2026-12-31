#!/usr/bin/env python3
"""把谱文编译成 MusicXML。有错误时不写文件，把每一处问题连同行号列出来。

    python3 -I compile.py 谱文.txt 输出.mxl          # 也可以写 .musicxml
    python3 -I compile.py 谱文.txt --check           # 只检查

没有错误时还会打印两样要对着谱面核对的东西：每个八度记号盖住了哪些音；曲子里有反复或跳转时，
按它们展开之后的演奏顺序（规则和 Staveflow 导入时用的相同）。谱文的写法见 ../references/format.md。
"""
import pathlib
import sys

sys.dont_write_bytecode = True  # 不在脚本目录里留 __pycache__
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import stf


def main(argv):
    if '--help' in argv or '-h' in argv:
        print(__doc__)
        return
    args = [a for a in argv if not a.startswith('--')]
    if not args or (len(args) < 2 and '--check' not in argv):
        sys.exit(__doc__)
    sc, pr = stf.parse(pathlib.Path(args[0]).read_text(encoding='utf-8'))
    if pr:
        print(pr.report())
    notes = sum(len(e.pitches) for m in sc.measures for v in m.voices for e in v.events)
    errors = len(pr.errors())
    print(f'{len(sc.measures)} 小节，{notes} 个音，{errors} 处错误，{len(pr) - errors} 处提示')
    if errors:
        sys.exit(1)
    order = stf.playback_order(sc)
    if order != list(range(len(sc.measures))):
        runs = []
        for i in order:
            if runs and runs[-1][1] + 1 == i:
                runs[-1][1] = i
            else:
                runs.append([i, i])
        heads = sum(len(e.pitches) for i in order for v in sc.measures[i].voices for e in v.events)
        print(f'演奏顺序（按反复和跳转展开）：' + ' → '.join(
            f'{sc.measures[a].number}' if a == b else f'{sc.measures[a].number}-{sc.measures[b].number}' for a, b in runs)
            + f'，共 {len(order)} 小节、{heads} 个音　← 对着谱面走一遍，看是不是这个顺序')
    for name, staff, m0, at0, m1, at1, names in stf.ottavas(sc):
        print(f'{name}（{"RH" if staff == 1 else "LH"}）m{m0}@{at0} 到 m{m1}@{at1}，盖住 {len(names)} 个音符或和弦：'
              f'{" ".join(names)}　← 谱面上这些音应该画在{"低" if name.endswith("a") else "高"}'
              f'{"两个" if name.startswith("15") else "一个"}八度的位置')
    if len(args) > 1:
        stf.write(sc, args[1])
        print(f'已写入 {args[1]}')


if __name__ == '__main__':
    main(sys.argv[1:])
