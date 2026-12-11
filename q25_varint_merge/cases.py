# -*- coding: utf-8 -*-
"""种子语料：多路升序变长整数记录流。"""
import random


def encode(values):
    out = bytearray()
    for v in values:
        while True:
            b = v & 0x7F
            v >>= 7
            if v:
                out.append(b | 0x80)
            else:
                out.append(b)
                break
    return bytes(out)


def sorted_run(seed, n=20000, span=1 << 56):
    rng = random.Random(seed)
    return encode(sorted(rng.randrange(0, span) for _ in range(n)))


def runs(seed, k=6, n=20000, span=1 << 56):
    return [sorted_run(seed * 1000 + i, n, span) for i in range(k)]


def broken(seed):
    rng = random.Random(seed)
    vals = sorted(rng.randrange(0, 1 << 20) for _ in range(400))
    return (encode(vals[:200]) + b"\xff" * 9 + b"\x7f"
            + encode(vals[200:]) + b"\x80\x80")


def blocks(data, size):
    return [data[i:i + size] for i in range(0, len(data), size)]
