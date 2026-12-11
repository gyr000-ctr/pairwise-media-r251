# -*- coding: utf-8 -*-
"""种子语料：带帧头与尾部校验和的媒体帧流。"""
import random

MAGIC = 0xA5


def frame_of(payload, flags=0):
    ln = len(payload)
    chk = (MAGIC + flags + (ln >> 8) + (ln & 0xFF) + sum(payload)) & 0xFF
    return bytes((MAGIC, flags, ln >> 8, ln & 0xFF)) + bytes(payload) + bytes((chk,))


def bad_checksum(frame):
    b = bytearray(frame)
    b[-1] ^= 0x5A
    return bytes(b)


def oversize_header(frame):
    b = bytearray(frame)
    b[2] = 0xFF
    b[3] = 0xFF
    return bytes(b)


def make_stream(seed, n_frames=60, corrupt_every=17, garbage=0):
    rng = random.Random(seed)
    out = bytearray()
    for i in range(n_frames):
        ln = rng.randrange(0, 340)
        payload = rng.randbytes(ln) if hasattr(rng, "randbytes") else bytes(
            rng.randrange(256) for _ in range(ln))
        fr = frame_of(payload, rng.randrange(256))
        if corrupt_every and i and i % corrupt_every == 0:
            fr = bad_checksum(fr) if i % 2 else oversize_header(fr)
        out += fr
    if garbage:
        out += bytes(rng.randrange(1, 0xA5) for _ in range(garbage))
    return bytes(out)


def big_stream(seed, total):
    rng = random.Random(seed)
    out = bytearray()
    while len(out) < total:
        ln = rng.randrange(180, 1800)
        out += frame_of(rng.randbytes(ln) if hasattr(rng, "randbytes") else bytes(
            rng.randrange(256) for _ in range(ln)), rng.randrange(256))
    return bytes(out[:total])


def sizes_for(length, step):
    step = max(1, int(step))
    out = []
    left = length
    while left > 0:
        out.append(min(step, left))
        left -= step
    return out


def blocks(data, size):
    return [data[i:i + size] for i in range(0, len(data), size)]
