# -*- coding: utf-8 -*-
"""只打印指标：吞吐与峰值额外内存。"""
import time
import tracemalloc

import cases
from core import ShardAccumulator


def main():
    data = cases.encode(cases.noise_stream(5))
    blocks = cases.blocks(data, 1024)
    total = sum(len(b) for b in blocks)

    tracemalloc.start()
    acc = ShardAccumulator()
    for b in blocks:
        acc.push(b)
    acc.finish()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()

    t0 = time.perf_counter()
    acc = ShardAccumulator()
    for b in blocks:
        acc.push(b)
    acc.finish()
    dt = time.perf_counter() - t0

    print("count=%d total=%.6e rejected=%d" % (acc.count, acc.snapshot()[1], acc.rejected))
    print("throughput=%.2f MB/s" % ((total / 1048576.0) / dt))
    print("peak_extra=%.1f KiB" % (peak / 1024.0))


if __name__ == "__main__":
    main()
