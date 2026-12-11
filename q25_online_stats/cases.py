# -*- coding: utf-8 -*-
"""种子语料：量级大、方差小的指标流。"""
import random


def series(seed, n=4096):
    rng = random.Random(seed)
    return [1e8 + 0.03 * rng.gauss(0.0, 1.0) for _ in range(n)]


def chunked(seed, parts=4, n=4096):
    vals = series(seed, n)
    size = n // parts
    return [vals[i * size:(i + 1) * size] for i in range(parts)]


def long_stream(seed, n=1 << 20):
    rng = random.Random(seed)
    base = 1e8
    return [base + 0.03 * rng.gauss(0.0, 1.0) for _ in range(n)]


def with_bad(seed, n=1000):
    rng = random.Random(seed)
    vals = [rng.uniform(-1.0, 1.0) for _ in range(n)]
    vals[3] = float("nan")
    vals[5] = float("inf")
    vals[8] = float("-inf")
    return vals
