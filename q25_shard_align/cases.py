# -*- coding: utf-8 -*-
"""种子语料：被任意字节边界切开的小端双精度数值流。"""
import array
import random
import sys


def encode(values):
    arr = array.array("d", [float(v) for v in values])
    if sys.byteorder != "little":
        arr.byteswap()
    return arr.tobytes()


def adversarial(seed, n_triplets=512):
    """量级悬殊的三元组，和很小但中间量很大。"""
    rng = random.Random(seed)
    out = []
    for _ in range(n_triplets):
        big = rng.choice((1e16, 3.7e15, 1e20)) * rng.choice((1.0, -1.0))
        out.append(big)
        out.append(rng.choice((1.0, 0.5, 0.25)))
        out.append(-big)
    return out


def noise_stream(seed, n=1 << 18):
    rng = random.Random(seed)
    return [rng.uniform(-1e6, 1e6) for _ in range(n)]


def mixed(seed, n=4096):
    """含非有限值与残片的畸形流。"""
    rng = random.Random(seed)
    vals = [rng.uniform(-100.0, 100.0) for _ in range(n)]
    vals[7] = float("nan")
    vals[11] = float("inf")
    vals[13] = float("-inf")
    return vals


def blocks(data, size):
    return [data[i:i + size] for i in range(0, len(data), size)]


def sizes_for(length, step):
    step = max(1, int(step))
    out = []
    left = length
    while left > 0:
        out.append(min(step, left))
        left -= step
    return out
