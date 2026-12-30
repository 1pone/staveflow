"""Compares staff images of the app with those of the snapshot example.
usage: compare.py <app frame.png> <snapshot.png> <side-by-side.png>"""
import sys
import numpy as np
from PIL import Image

a = Image.open(sys.argv[1]).convert("RGB")
b = Image.open(sys.argv[2]).convert("RGB")
a = a.crop((0, 0, *b.size))
d = np.abs(np.asarray(a, int) - np.asarray(b, int)).max(axis=2)
print(f"mean difference {d.mean():.2f}/255, pixels off by more than 64: {(d > 64).mean() * 100:.2f}%, "
      f"by more than 128: {(d > 128).mean() * 100:.3f}%")
out = Image.new("RGB", (b.width, b.height * 3 + 20), "red")
for i, im in enumerate([a, b, Image.fromarray(d.astype("uint8"))]):
    out.paste(im, (0, i * (b.height + 10)))
out.save(sys.argv[3])
