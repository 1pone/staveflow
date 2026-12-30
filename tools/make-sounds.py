#!/usr/bin/env python3
"""Makes the soundfonts offered as downloads (assets/sounds.tsv) from the original recordings.

    python3 -I tools/make-sounds.py yamaha-c5 SalamanderGrandPiano-V3+20200602.sf2 yamaha-c5.sf2
    python3 -I tools/make-sounds.py steinway-b <folder with the WAV files> steinway-b.sf2

yamaha-c5: https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html (1.27 GB), recorded by
Alexander Holm, CC BY 3.0. Uses 5 of the 16 velocity layers.

steinway-b: the 126 files of "Chordophones/Zithers/Grand Piano, Steinway B/NoSus" in
https://github.com/sgossner/VCSL (commit 7f9e4b5, 567 MB), by Versilian Studios, CC0 1.0. Has 3
velocity layers; a filter on the middle one fills the gap to the soft one. The rumble below the
notes is removed and neighbouring keys are made equally loud.

Both: no silence before the hammer, equal loudness of the layers (the synthesizer adds the
dynamics), and after the first seconds a loop that fades as fast as the recording did. Needs numpy.
"""
import mmap
import pathlib
import re
import struct
import sys
import wave

import numpy as np

LOUDNESS = -21.0  # dBFS, mean over the keys, first half second
# The fall of the volume envelope over its decay time in rustysynth
FALL = 80.1


def salamander(path):
    """{(layer, keys): (stereo, root, tuning)}"""
    f = open(path, "rb")
    m = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)

    def chunk(name):
        k = m.find(name, 0, 400) if name == b"smpl" else m.rfind(name)
        return k + 8, struct.unpack("<I", m[k + 4 : k + 8])[0]

    def records(name, fmt):
        a, n = chunk(name)
        return list(struct.iter_unpack(fmt, m[a : a + n]))

    a, n = chunk(b"smpl")
    pcm = np.frombuffer(m, "<i2", n // 2, a)
    samples = records(b"shdr", "<20sIIIIIBbHH")
    bags = [b[0] for b in records(b"ibag", "<HH")]
    gens = records(b"igen", "<Hh")
    zones = {}
    for z in range(len(bags) - 1):
        g = dict(gens[bags[z] : bags[z + 1]])
        s = samples[g[53]]
        name = s[0].rstrip(b"\0").decode()  # such as D#4v10_L
        assert s[5] == 48000
        layer = int(name[name.index("v") + 1 : -2])
        keys = (g[43] & 255, g[43] >> 8 & 255)
        zones.setdefault((layer, keys), {"root": s[6], "tune": g.get(52, 0)})[name[-1]] = pcm[s[1] : s[2]]
    return zones


def db(x):
    return 20 * np.log10(np.maximum(x, 1e-9))


def level(x, win):
    """Loudness in dB of each piece of that many samples."""
    n = x.shape[1] // win
    return db(np.sqrt((x[:, : n * win].reshape(2, n, win) ** 2).mean(axis=(0, 2))))


def cut(x, sr):
    """Starts just before the hammer."""
    e = np.abs(x).max(axis=0)
    a = max(int(np.argmax(e > e.max() * 0.03)) - sr // 500, 0)
    x = x[:, a:]
    x[:, :48] *= np.linspace(0, 1, 48, dtype=np.float32)
    return x


def shorten(x, root, sr):
    """Returns the sound, its loop and the decay in dB per second (None: it simply ends)."""
    win = sr // 20
    head = int(sr * np.interp(root, [21, 60, 84, 108], [3.6, 2.6, 1.6, 0.9]))
    lv = level(x, win)
    quiet = np.flatnonzero(lv < lv.max() - 62)
    end = int(quiet[0]) * win if len(quiet) else x.shape[1]
    if end < head + sr:
        x = x[:, :end].copy()
        x[:, -2 * win :] *= np.linspace(1, 0, min(2 * win, x.shape[1]), dtype=np.float32)
        return x, None, None
    # Long enough to see the slow second part of the decay
    loud = int(np.flatnonzero(lv > lv.max() - 48)[-1])
    a = head // win
    b = min(a + 160, max(loud, a + 40), end // win)
    decay = float(np.clip(-np.polyfit(np.arange(a, b) / 20, lv[a:b], 1)[0], 1.5, 60))
    # Undo the decay from the loop on: the envelope of the synthesizer brings it back
    t = (np.arange(x.shape[1]) - head) / sr
    flat = x * (10 ** (decay * t / 20)).astype(np.float32)
    # The place that resembles the start of the loop most
    w = sr // 8
    shortest, longest = sr // 2, min(sr * 11 // 10, x.shape[1] - head - w)
    ref, field = flat[:, head - w : head], flat[:, head + shortest - w : head + longest]
    size = 1 << int(np.ceil(np.log2(field.shape[1] + w)))
    cross = sum(np.fft.irfft(np.fft.rfft(f, size) * np.conj(np.fft.rfft(r, size)), size) for f, r in zip(field, ref))
    power = np.cumsum(np.concatenate([[0], (field**2).sum(axis=0)]))
    k = np.arange(field.shape[1] - w)
    match = cross[k] / np.sqrt((power[k + w] - power[k]) * (ref**2).sum() + 1e-12)
    best = int(np.argmax(match))
    rho, stop = float(np.clip(match[best], 0, 1)), head + shortest + best
    # Fade into what comes before the start, at constant loudness
    up = np.linspace(0, 1, w, dtype=np.float32)
    mix = (flat[:, stop - w : stop] * (1 - up) + ref * up) / np.sqrt(up**2 + (1 - up) ** 2 + 2 * rho * up * (1 - up))
    y = np.concatenate([x[:, :head], flat[:, head : stop - w], mix, flat[:, head : head + 8]], axis=1)
    return y, (head, stop), decay


def cents(seconds):
    return int(round(1200 * np.log2(seconds)))


def yamaha_c5(source):
    sr, zones = 48000, salamander(source)
    keys = sorted({k for _, k in zones})
    low, out = 1, []
    # Layer of the source, highest velocity that plays it
    for layer, high in [(2, 34), (5, 52), (9, 76), (12, 100), (15, 127)]:
        cuts = {}
        for k in keys:
            z = zones[layer, k]
            n = min(len(z["L"]), len(z["R"]))
            cuts[k] = cut(np.stack([z["L"][:n], z["R"][:n]]).astype(np.float32) / 32768, sr)
        mean = np.mean([db(np.sqrt((cuts[k][:, : sr // 2] ** 2).mean())) for k in keys if 36 <= k[0] <= 84])
        gain = 10 ** ((LOUDNESS - mean) / 20)
        for k in keys:
            z = zones[layer, k]
            out.append((f"{z['root']}v{layer}", cuts[k] * gain, k, z["root"], z["tune"], [(low, high, None)]))
        low = high + 1
    return sr, out


def rumble(x, sr, cutoff):
    """Takes away the low end (Butterworth, 4th order, no ringing before the hammer)."""
    size = 1 << int(np.ceil(np.log2(x.shape[1] + sr)))
    s = 1j * np.fft.rfftfreq(size, 1 / sr) / cutoff
    h = s**4 / ((s * s + 0.76537 * s + 1) * (s * s + 1.84776 * s + 1))
    return np.fft.irfft(np.fft.rfft(x, size) * h, size)[:, : x.shape[1]].astype(np.float32)


def octaves(x, sr, f0):
    """Loudness of the first moment in dB, for each octave from the note up."""
    n = 1 << 15
    power = (np.abs(np.fft.rfft(x[:, :n] * np.hanning(2 * n)[n:], n)) ** 2).sum(axis=0)
    f = np.fft.rfftfreq(n, 1 / sr)
    edges = [e for e in f0 * 2.0 ** np.arange(-0.5, 9) if e < 12000]
    centre = np.array([a * 2**0.5 for a in edges[:-1]])
    return centre, np.array([10 * np.log10(power[(f >= a) & (f < b)].sum() + 1e-12) for a, b in zip(edges, edges[1:])])


def steinway_b(source):
    sr, raw, tones = 44100, {}, "C C# D D# E F F# G G# A A# B".split()
    for p in pathlib.Path(source).glob("*.wav"):
        note, octave, layer = re.fullmatch(r"JHPiano_NoSus_Close_([A-G]#?)(\d)_vl(\d)_rr1", p.stem).groups()
        root = tones.index(note) + 12 * (int(octave) + 1)
        with wave.open(str(p)) as w:
            assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (sr, 2, 3)
            b = np.frombuffer(w.readframes(w.getnframes()), np.uint8).reshape(-1, 2, 3)
        x = np.zeros((*b.shape[:2], 4), np.uint8)
        x[..., 1:] = b
        x = x.view("<i4")[..., 0].T.astype(np.float32) / 2**31
        # The soft layer is noisier; in the others some of the thump of the key may stay
        f0 = 440 * 2 ** ((root - 69) / 12)
        raw[int(layer), root] = cut(rumble(x, sr, max(0.5 * f0, 20) if layer == "2" else np.clip(0.4 * f0, 20, 100)), sr)
    roots = sorted({r for _, r in raw})
    assert len(raw) == 3 * len(roots) == 126
    at = (np.array(roots) - 64) / 42
    # Every note on a smooth curve over the keyboard: the source evens out peaks, not loudness
    for layer in (2, 3, 4):
        have = np.array([db(np.sqrt((raw[layer, r][:, : sr // 2] ** 2).mean())) for r in roots])
        want = np.polyval(np.polyfit(at, have, 3), at)
        middle = [36 <= r <= 84 for r in roots]
        want += LOUDNESS - want[middle].mean()
        print(f"layer {layer}: moved by {(want - have).min():.1f} to {(want - have).max():.1f} dB")
        for r, g in zip(roots, want - have):
            raw[layer, r] *= 10 ** (g / 20)
    # Cutoffs that put the middle layer at a third and two thirds between soft and middle
    cutoffs = []
    for r in roots:
        f0 = 440 * 2 ** ((r - 69) / 12)
        f, soft = octaves(raw[2, r], sr, f0)
        f, mid = octaves(raw[3, r], sr, f0)
        heard = mid > mid.max() - 50
        steps = f0 * 2 ** np.linspace(0, 7, 200)
        filtered = np.array([mid - 10 * np.log10(1 + (f / c) ** 4) for c in steps])
        cutoffs.append([np.log2(steps[np.argmin(((filtered - np.minimum(mid, soft + (mid - soft) * t))[:, heard] ** 2).sum(axis=1))])
                        for t in (1 / 3, 2 / 3)])
    curves = [np.polyval(np.polyfit(at, c, 2), at) for c in np.array(cutoffs).T]
    print("cutoffs", *(" ".join(f"{2**v:.0f}" for v in c[::6]) for c in curves), sep="\n  ")
    out = []
    for i, r in enumerate(roots):
        keys = (roots[i - 1] + 1 if i else 21, r if i + 1 < len(roots) else 108)
        low, high = (int(round(1200 * (c[i] - np.log2(8.176)))) for c in curves)
        out.append((f"{r}v2", raw[2, r], keys, r, 0, [(1, 36, None)]))
        out.append((f"{r}v3", raw[3, r], keys, r, 0, [(37, 48, low), (49, 62, high), (63, 90, None)]))
        out.append((f"{r}v4", raw[4, r], keys, r, 0, [(91, 127, None)]))
    return sr, out


SOUNDS = {
    "yamaha-c5": (yamaha_c5, "Yamaha C5", "Yamaha C5 (Salamander, reduced)", "Alexander Holm",
                  "Salamander Grand Piano by Alexander Holm, CC BY 3.0",
                  "Made from Salamander Grand Piano V3 by Alexander Holm (SF2 by FreePats), licensed under "
                  "https://creativecommons.org/licenses/by/3.0/. Changed for Staveflow: fewer velocity layers, "
                  "shorter looped samples, layers matched in loudness."),
    "steinway-b": (steinway_b, "Steinway B", "Steinway B (VCSL, reduced)", "Versilian Studios",
                   "Versilian Community Sample Library, CC0 1.0 (public domain)",
                   "Made from Grand Piano, Steinway B, in https://github.com/sgossner/VCSL by Versilian Studios, "
                   "https://creativecommons.org/publicdomain/zero/1.0/. Changed for Staveflow: shorter looped "
                   "samples, rumble removed, keys and layers matched in loudness."),
}


def main(which, source, target):
    make, name, title, author, rights, comment = SOUNDS[which]
    sr, zones = make(source)
    pcms, shdr, bags, gens, at, top = [], [], [], [], 0, 0
    for label, x, keys, root, tune, velocities in zones:
        y, loop, decay = shorten(x, root, sr)
        top = max(top, np.abs(y).max())
        n = y.shape[1]
        first = len(shdr)
        for ch, kind in enumerate([4, 2]):
            pcm = np.concatenate([np.round(y[ch] * 32767), np.zeros(46)]).astype("<i2")
            pcms.append(pcm)
            a, b = loop or (8, n - 8)
            shdr.append(struct.pack("<20sIIIIIBbHH", f"{label}{'LR'[ch]}".encode(), at, at + n,
                                    at + a, at + b, sr, root, 0, first + 1 - ch, kind))
            at += len(pcm)
        for low, high, cutoff in velocities:
            for ch, pan in enumerate([-500, 500]):
                g = [(43, keys[0] | keys[1] << 8), (44, low | high << 8), (17, pan), (38, 0), (52, tune)]
                if cutoff:
                    g.append((8, min(cutoff, 13500)))
                if loop:
                    # The envelope holds until the loop begins, for every key of the zone
                    g += [(35, cents(loop[0] / sr) + (root - 60) * 100), (39, 100),
                          (36, cents(FALL / decay)), (37, 1000), (54, 1)]
                bags.append(len(gens))
                gens += g + [(53, first + ch)]
    print(f"{len(zones)} samples, peak {top:.2f}")
    assert top < 1

    def chunk(name, data):
        return name + struct.pack("<I", len(data)) + data + b"\0" * (len(data) & 1)

    def text(s):
        s = s.encode() + b"\0"
        return s + b"\0" * (len(s) & 1)

    bags.append(len(gens))
    gens.append((0, 0))
    shdr.append(struct.pack("<20sIIIIIBbHH", b"EOS", *[0] * 9))
    pack = lambda fmt, rows: b"".join(struct.pack(fmt, *r) for r in rows)
    info = b"INFO" + chunk(b"ifil", struct.pack("<HH", 2, 1)) + chunk(b"isng", text("EMU8000"))
    info += chunk(b"INAM", text(title)) + chunk(b"IENG", text(author))
    info += chunk(b"ICOP", text(rights))
    info += chunk(b"ICMT", text(comment))
    pdta = b"pdta" + chunk(b"phdr", pack("<20sHHHIII", [(name.encode(), 0, 0, 0, 0, 0, 0), (b"EOP", 0, 0, 1, 0, 0, 0)]))
    pdta += chunk(b"pbag", pack("<HH", [(0, 0), (1, 0)])) + chunk(b"pmod", bytes(10))
    pdta += chunk(b"pgen", pack("<HH", [(41, 0), (0, 0)]))
    pdta += chunk(b"inst", pack("<20sH", [(name.encode(), 0), (b"EOI", len(bags) - 1)]))
    pdta += chunk(b"ibag", pack("<HH", [(b, 0) for b in bags])) + chunk(b"imod", bytes(10))
    pdta += chunk(b"igen", b"".join(struct.pack("<Hh" if v < 0 else "<HH", g, v) for g, v in gens))
    pdta += chunk(b"shdr", b"".join(shdr))
    body = b"sfbk" + chunk(b"LIST", info) + chunk(b"LIST", b"sdta" + chunk(b"smpl", b"".join(p.tobytes() for p in pcms)))
    body += chunk(b"LIST", pdta)
    with open(target, "wb") as f:
        f.write(chunk(b"RIFF", body))
    print(f"{target}: {len(body) + 8} bytes, as assets/sounds.tsv must say")


main(*sys.argv[1:])
