#!/usr/bin/env python3
"""扫描件、图片、读不出音符的 PDF：把每页变成图，找出每行谱和每条小节线，供 crop.py 按小节裁图。

    uv run --no-project --with pymupdf --with numpy python -I pages.py 乐谱.pdf 输出目录
    uv run --no-project --with pymupdf --with numpy python -I pages.py 第1页.png 第2页.jpg 输出目录
    uv run --no-project --with pymupdf --with numpy python -I pages.py 乐谱.pdf 输出目录 --skip 1,17

    --skip 序号   这几块不是小节，并进它右边那个小节，然后重新编号。一行谱开头如果是「谱号、拍号，紧跟着
                 反复开始记号」，那一窄条也会被当成一个小节；脚本会提示它的序号，看过整页图确认之后用这个选项

输出目录里得到：
    page-1.png …   每页一张图，用来看全貌，也可以交给 homr
    pages.pdf      把各页合成的 PDF，crop.py 从它裁图（输入本来就是 PDF 时是原件的副本）
    layout.json    每个小节在页面上的位置，格式和 extract.py 写的一样

靠的是谱线和小节线都是长直线：干净的谱面（导出的图、平整的扫描件）能找准。整页歪了几度以内会先摆正
（这时 page-N.png 和 pages.pdf 都是摆正之后的）；手机拍的照片有透视变形、纸面不平，摆正了也可能找不到。
找不到时 layout.json 里没有小节，用 crop.py --box 手工指定范围。
单行谱（不是钢琴大谱表）的小节线容易和符干混淆，结果要对着 page-N.png 看一眼。
"""
import json
import pathlib
import sys

import numpy as np
import pymupdf

IMAGES = {'.png', '.jpg', '.jpeg', '.tif', '.tiff', '.bmp', '.webp', '.gif'}


def join(paths, target):
    """把图片按顺序合成一个 PDF；已经是 PDF 就原样复制。"""
    if len(paths) == 1 and paths[0].suffix.lower() == '.pdf':
        target.write_bytes(paths[0].read_bytes())
        return
    doc = pymupdf.open()
    for p in paths:
        if p.suffix.lower() == '.pdf':
            doc.insert_pdf(pymupdf.open(p))
            continue
        if p.suffix.lower() not in IMAGES:
            sys.exit(f'不认识的文件类型：{p}')
        pix = pymupdf.Pixmap(str(p))
        # 当作 300dpi：一个像素 0.24pt
        page = doc.new_page(width=pix.width * 72 / 300, height=pix.height * 72 / 300)
        page.insert_image(page.rect, filename=str(p))
    doc.save(target, deflate=True, garbage=3)


def scale_for(page):
    """渲染倍数：有内嵌图片就按它原本的像素数，否则按 300dpi；宽度限制在 1600 到 3600 像素。"""
    width = 300 / 72 * page.rect.width
    images = page.get_images(full=True)
    if len(images) == 1:
        width = images[0][2]
    return min(max(width, 1600), 3600) / page.rect.width


def threshold(gray):
    """大津法：找一个把纸和墨分开的灰度。"""
    hist = np.bincount(gray.ravel(), minlength=256).astype(float)
    total, levels = hist.sum(), np.arange(256)
    w0 = np.cumsum(hist)
    m0 = np.cumsum(hist * levels)
    w1 = total - w0
    with np.errstate(divide='ignore', invalid='ignore'):
        between = (m0[-1] * w0 - m0 * total) ** 2 / (w0 * w1)
    return int(np.nanargmax(between))


def sharpness(ink, deg):
    """把图错切 deg 度之后，每行墨点数的起伏有多大。谱线摆平时最大。"""
    height, width = ink.shape
    shift = np.round((np.arange(width) - width / 2) * np.tan(np.radians(deg))).astype(int)
    rows = (np.arange(height)[:, None] + shift[None, :]) % height
    return float(np.var(ink[rows, np.arange(width)[None, :]].sum(axis=1)))


def skew(ink):
    """估计整页歪了多少度（正负 5 度以内）。先粗找再细找。"""
    step = max(1, ink.shape[1] // 900)
    small = ink[::step, ::step]
    best = max(np.arange(-5, 5.01, 0.25), key=lambda d: sharpness(small, d))
    best = max(np.arange(best - 0.25, best + 0.251, 0.05), key=lambda d: sharpness(small, d))
    return float(best)


def render(page, z, deg=0.0):
    """把一页画成灰度图，可以顺便转一个角度。返回 (图, 是不是墨的布尔数组)。"""
    pix = page.get_pixmap(matrix=pymupdf.Matrix(z, z).prerotate(deg), colorspace=pymupdf.csGRAY, alpha=False)
    gray = np.frombuffer(pix.samples, dtype=np.uint8).reshape(pix.height, pix.stride)[:, :pix.width]
    return pix, gray < threshold(gray)


def runs(mask):
    """布尔数组里每一段连续为真的 (起点, 终点)，终点包含在内。"""
    edges = np.flatnonzero(np.diff(np.concatenate(([False], mask, [False])).astype(np.int8)))
    return [(int(a), int(b) - 1) for a, b in zip(edges[::2], edges[1::2])]


def find_staves(ink):
    """找五条等距的长横线。

    谱线的特点是从头到尾连成一条。又长又平的符杠、一排加线、八度记号的虚线加起来也能占去半行，
    但每一段都短，所以不看一行里有多少墨，看最长的那一段有多长。
    """
    height, width = ink.shape
    cand = np.flatnonzero(ink.mean(axis=1) >= 0.3)
    keep = np.zeros(height, dtype=bool)
    if len(cand):
        rows = ink[cand].copy()
        for d in range(1, max(2, width // 600) + 1):  # 扫描件的谱线常有小断口，先补上
            rows[:, d:] |= ink[cand][:, :-d]
        idx = np.arange(width)
        last_gap = np.maximum.accumulate(np.where(rows, -1, idx), axis=1)
        keep[cand] = (idx - last_gap).max(axis=1) >= 0.4 * width
    lines = [((a + b) / 2, b - a + 1) for a, b in runs(keep)]
    staves, i = [], 0
    while i + 4 < len(lines):
        ys = [y for y, _ in lines[i:i + 5]]
        gaps = np.diff(ys)
        sp = float(np.median(gaps))
        if sp >= 4 and np.all(np.abs(gaps - sp) <= 0.2 * sp):
            rows = [int(round(y)) for y in ys]
            cols = np.flatnonzero(ink[rows].sum(axis=0) >= 3)
            staves.append({'top': ys[0], 'bottom': ys[4], 'sp': sp, 'x0': int(cols[0]), 'x1': int(cols[-1])})
            i += 5
        else:
            i += 1
    return staves


def find_systems(ink, staves):
    """相邻两行五线谱的左端有竖线连着，就属于同一行谱（钢琴的大谱表）。"""
    systems = []
    for st in staves:
        prev = systems[-1][-1] if systems else None
        if prev is not None:
            a, b = int(prev['bottom']) + 1, int(st['top'])
            x0 = max(0, min(prev['x0'], st['x0']) - int(prev['sp']))
            strip = ink[a:b, x0:x0 + int(4 * prev['sp'])]
            if b > a and strip.size and strip.mean(axis=0).max() >= 0.95:
                systems[-1].append(st)
                continue
        systems.append([st])
    return systems


def find_bars(ink, system):
    sp = float(np.mean([s['sp'] for s in system]))
    top, bottom = int(round(system[0]['top'])), int(round(system[-1]['bottom']))
    x0, x1 = min(s['x0'] for s in system), max(s['x1'] for s in system)
    full = ink[top:bottom + 1].mean(axis=0) >= 0.9
    if len(system) == 1:
        # 单行谱：符干也可能正好贯穿五线，小节线的特点是上下都不出头
        k = max(2, int(0.45 * sp))
        over = ink[max(0, top - k):max(0, top - 2)].mean(axis=0) > 0.3
        under = ink[bottom + 3:bottom + 1 + k].mean(axis=0) > 0.3
        full &= ~over & ~under
    xs = [((a + b) / 2, b - a + 1) for a, b in runs(full) if x0 - sp <= a and b <= x1 + sp]
    # 开头的连谱线不算；挨得很近的是双线或终止线，算一条
    xs = [x for x in xs if x[0] > x0 + 1.5 * sp]
    bars, heavy = [], []
    for x, width in xs:
        if bars and x - bars[-1] < 1.6 * sp:
            bars[-1] = x
            heavy[-1] = heavy[-1] or width > 0.35 * sp
        else:
            bars.append(x)
            heavy.append(width > 0.35 * sp)
    if not bars or bars[-1] < x1 - 2 * sp:
        bars.append(float(x1))
        heavy.append(False)
    # 第一块又窄、右边又是粗线：多半只是谱号和拍号，后面跟着反复开始记号
    return [float(x0)] + bars, bool(heavy[0]) and bars[0] - x0 < 14 * sp


def main(argv):
    if '--help' in argv or '-h' in argv:
        print(__doc__)
        return
    skip = set()
    if '--skip' in argv:
        i = argv.index('--skip')
        try:
            skip = {int(v) for v in argv[i + 1].split(',')}
        except (IndexError, ValueError):
            sys.exit('--skip 后面写要去掉的序号，用逗号隔开，比如 --skip 1,17')
        argv = argv[:i] + argv[i + 2:]
    if len(argv) < 2:
        sys.exit(__doc__)
    *inputs, out = map(pathlib.Path, argv)
    out.mkdir(parents=True, exist_ok=True)
    join(inputs, out / 'pages.pdf')
    doc = pymupdf.open(out / 'pages.pdf')
    layout = {'pages': [], 'measures': []}
    number = block = 0  # block 是去掉 --skip 之前的序号
    turned = {}
    doubtful = []
    for no, page in enumerate(doc):
        z = scale_for(page)
        pix, ink = render(page, z)
        deg = skew(ink)
        if abs(deg) >= 0.1:
            # 错切和旋转的方向约定不值得推导：两个方向各转一次，留下谱线更平的那个
            pix, ink = max((render(page, z, d) for d in (deg, -deg)), key=lambda r: sharpness(r[1], 0))
            turned[no] = (pix.width / z, pix.height / z)
            print(f'第 {no + 1} 页歪了大约 {abs(deg):.1f} 度，已经摆正')
        pix.save(out / f'page-{no + 1}.png')
        systems = find_systems(ink, find_staves(ink))
        width, height = turned.get(no, (page.rect.width, page.rect.height))
        layout['pages'].append({'width': width, 'height': height, 'png': f'page-{no + 1}.png', 'scale': z})
        counts = []
        for k, system in enumerate(systems):
            bars, narrow = find_bars(ink, system)
            sp = float(np.mean([s['sp'] for s in system]))
            top, bottom = system[0]['top'], system[-1]['bottom']
            # 裁图的上下界一直到相邻那行谱的边上：踏板、八度记号常常比两行谱的中线离得还远
            y0 = systems[k - 1][-1]['bottom'] + sp if k else top - 9 * sp
            y1 = systems[k + 1][0]['top'] - sp if k + 1 < len(systems) else bottom + 9 * sp
            counts.append(0)
            left = None  # 被 --skip 去掉的那一块的左边：并给它右边的小节，谱号和调号才不会从裁图里消失
            for j, (a, b) in enumerate(zip(bars, bars[1:])):
                block += 1
                if block in skip:
                    left = a if left is None else left
                    continue
                if j == 0 and narrow:
                    doubtful.append((block, no + 1, k + 1, (b - a) / sp))
                number += 1
                counts[-1] += 1
                a, left = (left if left is not None else a), None
                layout['measures'].append({'number': number, 'page': no, 'x0': a / z, 'x1': b / z,
                                           'y0': max(0, y0) / z, 'y1': min(pix.height, y1) / z,
                                           'top': top / z, 'bottom': bottom / z, 'sp': sp / z,
                                           'staves': [[s['top'] / z, s['bottom'] / z] for s in system]})
        if systems:
            kinds = '、'.join(sorted({f'{len(s)} 行五线谱一组' for s in systems}))
            print(f'第 {no + 1} 页：{len(systems)} 行谱（{kinds}），每行的小节数 {counts}')
        else:
            print(f'第 {no + 1} 页：没找到五线谱（图片歪斜、太模糊，或者这页不是乐谱）')
    if turned:
        # 裁图要从摆正之后的页面裁：把转过的页换成它的图
        fixed = pymupdf.open()
        for no in range(len(doc)):
            if no in turned:
                page = fixed.new_page(width=turned[no][0], height=turned[no][1])
                page.insert_image(page.rect, filename=str(out / f'page-{no + 1}.png'))
            else:
                fixed.insert_pdf(doc, from_page=no, to_page=no)
        pages = len(doc)
        doc.close()
        fixed.save(out / 'pages.tmp.pdf', deflate=True, garbage=3)
        fixed.close()
        (out / 'pages.tmp.pdf').replace(out / 'pages.pdf')
    else:
        pages = len(doc)
    (out / 'layout.json').write_text(json.dumps(layout, ensure_ascii=False, indent=1), encoding='utf-8')
    print(f'共 {pages} 页，{number} 个小节。已写入 {out}/page-N.png、pages.pdf、layout.json')
    for b, pg, row, width in doubtful:
        print(f'注意：第 {b} 块（第 {pg} 页第 {row} 行的开头）只有 {width:.0f} 个线间距宽，右边是粗的小节线。'
              f'它可能不是小节，只是谱号和拍号后面跟着反复开始记号。看一眼 page-{pg}.png，'
              f'确实不是小节就加 --skip {b} 重新运行（有几处就写 --skip {b},…）。')
    if not number:
        print('没有找到小节：用 crop.py --box 页,左,上,右,下（page-N.png 上的像素）手工裁图。')
        sys.exit(1)


if __name__ == '__main__':
    main(sys.argv[1:])
