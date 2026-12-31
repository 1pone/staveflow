#!/usr/bin/env python3
"""把乐谱 PDF 的指定小节裁成放大的图片，用来对着谱面核对谱文。

    uv run --no-project --with pymupdf python -I crop.py 乐谱.pdf layout.json 输出目录 12        # 第 12 小节
    uv run --no-project --with pymupdf python -I crop.py 乐谱.pdf layout.json 输出目录 12-14     # 第 12 到 14 小节
    uv run --no-project --with pymupdf python -I crop.py 乐谱.pdf layout.json 输出目录 all       # 全曲，每张 2 小节

    --per N      每张图放几个小节（all 时默认 2；写了范围时默认同一行谱的放在一张里）
    --width N    图片最宽多少像素（默认 1500）
    --height N   图片最高多少像素（默认 1600）。又窄又高的图按高度定大小，免得出一张特别长的图
    --x 30-60    只要这张图从左往右 30% 到 60% 的那一段；--y 40-100 是从上往下。看图时估个大概的百分比就行，
                 不用换算像素。图片名后面多一个 -x30-60、-y40-100
    --split N    把每张图横着切成 N 段各出一张（相邻两段有重叠），图片名后面多一个 -a、-b……
                 看图工具会把大图缩小，想看得更清楚要靠裁得更小，而不是把 --width 调大
    --score 文件  同时打印这些小节的谱文，方便逐行对照
    --staff N    只裁这一行谱里从上往下第 N 个谱表（钢琴谱 1 是右手、2 是左手），连同它上下的加线、
                 踏板和八度记号。图小了同样的宽度就放得更大，看加线和符尾时用。图片名后面多一个 -s1、-s2
    --box 页,左,上,右,下 [--name 名字]
                 不按小节，直接裁一块：页从 1 数起，坐标是 pages.py 写的 page-N.png 上的像素
                 （layout.json 里没有记录倍数时按 PDF 的 pt 算）。用来放大看某个和弦，
                 或者 layout.json 里没有小节的时候手工裁。这时不用写小节号。

layout.json 由 extract.py（数字版 PDF）或 pages.py（扫描件、图片）生成。
跨行的范围会按行拆成几张图。图片名是 m012.png 或 m012-014.png。
每张图下面会打印它的 --box 范围：想再放大其中一块，用 --x、--y，或者照着这几个数缩小范围。
"""
import json
import pathlib
import re
import sys

import pymupdf


def main(argv):
    if '--help' in argv or '-h' in argv:
        print(__doc__)
        return
    opts = {'--per': None, '--width': '1500', '--height': '1600', '--score': None, '--box': None, '--name': None,
            '--staff': None, '--split': '1', '--x': None, '--y': None}
    args = []
    it = iter(argv)
    for a in it:
        if a in opts:
            opts[a] = next(it, None)
        else:
            args.append(a)
    if len(args) != (3 if opts['--box'] else 4):
        sys.exit(__doc__)
    pdf, layout, out = args[:3]
    doc = pymupdf.open(pdf)
    layout = json.loads(pathlib.Path(layout).read_text(encoding='utf-8'))
    measures = layout['measures']
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    width, height = int(opts['--width']), int(opts['--height'])

    def part_of(key):
        # --x、--y 写的是百分比范围
        if not opts[key]:
            return None
        r = re.fullmatch(r'(\d+(?:\.\d+)?)-(\d+(?:\.\d+)?)', opts[key])
        if not r or not 0 <= float(r.group(1)) < float(r.group(2)) <= 100:
            sys.exit(f'{key} 的写法是百分比范围，比如 {key} 30-60')
        return float(r.group(1)) / 100, float(r.group(2)) / 100

    cut_x, cut_y = part_of('--x'), part_of('--y')

    def save(page, rect, file, z):
        zoom = min(width / rect.width, height / rect.height)
        page.get_pixmap(matrix=pymupdf.Matrix(zoom, zoom), clip=rect).save(file)
        print(file)
        print(f'    --box {page.number + 1},{rect.x0 * z:.0f},{rect.y0 * z:.0f},{rect.x1 * z:.0f},{rect.y1 * z:.0f}')

    if opts['--box']:
        try:
            no, *box = (float(v) for v in opts['--box'].split(','))
            page = doc[int(no) - 1]
            x0, y0, x1, y1 = box
        except (ValueError, IndexError):
            sys.exit('--box 的写法是 页,左,上,右,下，例如 --box 1,180,430,740,1110')
        z = layout['pages'][int(no) - 1].get('scale', 1)
        clip = pymupdf.Rect(x0 / z, y0 / z, x1 / z, y1 / z) & page.rect
        if clip.is_empty:
            sys.exit('这个范围在页面之外')
        name = (opts['--name'] or f'p{int(no)}-{int(x0)}-{int(y0)}') + '.png'
        save(page, clip, out / name, z)
        return
    what = args[3]
    if not measures:
        sys.exit('layout.json 里没有小节，用 --box 页,左,上,右,下 手工裁图')
    last = measures[-1]['number']
    if what == 'all':
        chosen, per = measures, int(opts['--per'] or 2)
    else:
        r = re.fullmatch(r'(\d+)(?:-(\d+))?', what)
        if not r:
            sys.exit(__doc__)
        a, b = int(r.group(1)), int(r.group(2) or r.group(1))
        if not 1 <= a <= b <= last:
            sys.exit(f'小节号要在 1 到 {last} 之间')
        chosen, per = measures[a - 1:b], int(opts['--per'] or 0)
    ranges, row = [], []
    for m in chosen:
        # 同一行谱里凑够 per 个小节出一张图；换行必须另起一张
        if row and (len(row) == per or (m['page'], m['top']) != (row[0]['page'], row[0]['top'])):
            ranges.append(row)
            row = []
        row.append(m)
    ranges.append(row)
    text = pathlib.Path(opts['--score']).read_text(encoding='utf-8') if opts['--score'] else ''
    blocks = {int(b.split()[0][1:]): b.rstrip() for b in re.split(r'\n(?=m\d+\b)', text) if re.match(r'm\d+\b', b)}
    for row in ranges:
        first, end = row[0], row[-1]
        sp = first['sp']
        # 上下各留出加线、踏板和八度记号的位置，左右留一点好看清小节线两侧
        clip = pymupdf.Rect(first['x0'] - 2 * sp, max(first['y0'], first['top'] - 9 * sp),
                            end['x1'] + 2 * sp, min(first['y1'], first['bottom'] + 9 * sp))
        tag = ''
        if opts['--staff']:
            staves = first.get('staves') or []
            k = int(opts['--staff']) - 1
            if not 0 <= k < len(staves):
                sys.exit(f'--staff 要在 1 到 {len(staves)} 之间' if staves else
                         'layout.json 里没有每个谱表的位置，重新运行 extract.py 或 pages.py 生成一次')
            # 一直裁到相邻谱表最近的那条线：两个谱表之间的加线、力度、文字在两边的图里都是完整的
            if k > 0:
                clip.y0 = staves[k - 1][1] - 0.5 * sp
            if k + 1 < len(staves):
                clip.y1 = staves[k + 1][0] + 0.5 * sp
            tag = f'-s{k + 1}'
        page = doc[first['page']]
        clip &= page.rect
        if cut_x:
            clip.x0, clip.x1 = clip.x0 + cut_x[0] * clip.width, clip.x0 + cut_x[1] * clip.width
            tag += f'-x{opts["--x"]}'
        if cut_y:
            clip.y0, clip.y1 = clip.y0 + cut_y[0] * clip.height, clip.y0 + cut_y[1] * clip.height
            tag += f'-y{opts["--y"]}'
        z = layout['pages'][first['page']].get('scale', 1)
        parts = max(1, int(opts['--split']))
        name = f'm{first["number"]:03d}' + (f'-{end["number"]:03d}' if end is not first else '') + tag
        for i in range(parts):
            part = pymupdf.Rect(clip)
            if parts > 1:
                # 每段向两边多留 1.5 间，正好压在切口上的音符总有一段里是完整的
                part.x0 = max(clip.x0, clip.x0 + i * clip.width / parts - 1.5 * sp)
                part.x1 = min(clip.x1, clip.x0 + (i + 1) * clip.width / parts + 1.5 * sp)
            save(page, part, out / (name + (f'-{"abcdefghijklmnop"[i]}' if parts > 1 else '') + '.png'), z)
        for m in row:
            if m['number'] in blocks:
                print(blocks[m['number']])


if __name__ == '__main__':
    main(sys.argv[1:])
