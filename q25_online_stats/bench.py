# -*- coding: utf-8 -*-
"""只打印指标：累计速率与峰值常驻内存。"""
import time
import tracemalloc

import cases
from core import MomentOnline


def main():
    vals = cases.long_stream(9)

    tracemalloc.start()
    m = MomentOnline()
    for v in vals:
        m.update(v)
    n, mean, m2 = m.result()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()

    t0 = time.perf_counter()
    m = MomentOnline()
    for v in vals:
        m.update(v)
    m.result()
    dt = time.perf_counter() - t0

    print("count=%d mean=%.9f m2=%.9f" % (n, mean, m2))
    print("rate=%.0f samples/s" % (len(vals) / dt))
    print("peak=%.1f KiB" % (peak / 1024.0))


if __name__ == "__main__":
    main()
