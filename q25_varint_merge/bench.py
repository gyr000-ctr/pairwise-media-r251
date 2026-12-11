# -*- coding: utf-8 -*-
"""只打印指标：合并吞吐与峰值额外内存。"""
import time
import tracemalloc

import cases
from core import VarintMerger


def main():
    runs = cases.runs(3, 6, 50000, 1 << 56)
    total = sum(len(r) for r in runs)

    tracemalloc.start()
    m = VarintMerger()
    for r in runs:
        m.add_run(r)
    count = 0
    for _ in m.merge():
        count += 1
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()

    t0 = time.perf_counter()
    m = VarintMerger()
    for r in runs:
        m.add_run(r)
    n = 0
    for _ in m.merge():
        n += 1
    dt = time.perf_counter() - t0

    print("records=%d rejected=%d" % (n, m.rejected))
    print("throughput=%.2f MB/s" % ((total / 1048576.0) / dt))
    print("peak_extra=%.1f KiB" % (peak / 1024.0))


if __name__ == "__main__":
    main()
