# -*- coding: utf-8 -*-
"""验收：只断行为（与只读参照一致 / 到达顺序无关 / 非法输入被拒 / 资源与吞吐）。"""
import time
import tracemalloc

import cases
from core import VarintMerger
from core.gold import VarintMerger as GoldMerger


def collect(cls, runs):
    m = cls()
    for r in runs:
        m.add_run(r)
    out = list(m.merge())
    return out, m.rejected


def main():
    for seed, k, n in ((71, 4, 3000), (72, 7, 1500), (73, 1, 5000)):
        corpus = cases.runs(seed, k, n)
        want, want_rej = collect(GoldMerger, corpus)
        assert want == sorted(want), "参照输出未升序"
        got, got_rej = collect(VarintMerger, corpus)
        assert got == want, "合并结果与参照不一致（长度 %d != %d）" % (len(got), len(want))
        assert got_rej == want_rej, "坏记录计数 %d != 参照 %d" % (got_rej, want_rej)
        rev, rev_rej = collect(VarintMerger, list(reversed(corpus)))
        assert rev == want, "到达顺序反过来后结果与参照不一致"
        assert rev_rej == want_rej, "到达顺序反过来后坏记录计数不一致"

    bad = cases.broken(74)
    want, want_rej = collect(GoldMerger, [bad])
    got, got_rej = collect(VarintMerger, [bad])
    assert got == want, "畸形流下合并结果与参照不一致"
    assert got_rej == want_rej and got_rej >= 2, "畸形记录未被拒绝（%d）" % got_rej

    m = VarintMerger()
    m.add_run(bad)
    out = list(m.merge())
    assert out == want, "拒绝畸形记录后入口不可用"

    corpus = cases.runs(75, 6, 20000, 1 << 56)
    total = sum(len(r) for r in corpus)
    tracemalloc.start()
    m = VarintMerger()
    for r in corpus:
        m.add_run(r)
    n = 0
    for _ in m.merge():
        n += 1
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    assert peak <= 16 * 1024, "峰值额外内存 %d 字节超过 16 KB" % peak

    t0 = time.perf_counter()
    m = VarintMerger()
    for r in corpus:
        m.add_run(r)
    n2 = 0
    for _ in m.merge():
        n2 += 1
    dt = time.perf_counter() - t0
    mbs = (total / 1048576.0) / dt
    assert mbs >= 1.0, "吞吐 %.2f MB/s 低于 1 MB/s" % mbs

    print("records=%d peak=%.1f KiB throughput=%.2f MB/s rejected=%d"
          % (n2, peak / 1024.0, mbs, m.rejected))


if __name__ == "__main__":
    main()
