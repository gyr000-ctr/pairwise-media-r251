# -*- coding: utf-8 -*-
"""验收：只断行为（与只读参照一致 / 合并顺序不变 / 非法输入被拒 / 资源）。"""
import itertools
import tracemalloc

import cases
from core import MomentOnline
from core.gold import MomentOnline as GoldMoment


def feed(cls, values):
    m = cls()
    for v in values:
        m.update(v)
    return m


def rel(got, want):
    return abs(got - want) / max(1.0, abs(want))


def main():
    vals = cases.series(61)
    gold = feed(GoldMoment, vals).result()
    seq = feed(MomentOnline, vals)
    got = seq.result()
    assert got[0] == gold[0], "计数不一致"
    assert rel(got[1], gold[1]) <= 1e-12, "均值相对误差 %.3e" % rel(got[1], gold[1])
    assert rel(got[2], gold[2]) <= 1e-12, "二阶中心矩相对误差 %.3e" % rel(got[2], gold[2])
    main = got

    parts = cases.chunked(62, 4)
    states = [feed(MomentOnline, p) for p in parts]
    gparts = feed(GoldMoment, [v for p in parts for v in p]).result()
    for order in list(itertools.permutations(range(4)))[:6]:
        merged = MomentOnline()
        for idx in order:
            merged.merge(states[idx])
        res = merged.result()
        assert res[0] == gparts[0], "合并顺序 %r 下计数不一致" % (order,)
        assert rel(res[1], gparts[1]) <= 1e-12, "合并顺序 %r 下均值相对误差 %.3e" % (
            order, rel(res[1], gparts[1]))
        assert rel(res[2], gparts[2]) <= 1e-12, "合并顺序 %r 下中心矩相对误差 %.3e" % (
            order, rel(res[2], gparts[2]))

    seq2 = feed(MomentOnline, [v for p in parts for v in p]).result()
    assert rel(seq2[1], gparts[1]) <= 1e-12 and rel(seq2[2], gparts[2]) <= 1e-12, \
        "切批后整体累计与参照不一致"

    vals = cases.with_bad(63)
    gold = feed(GoldMoment, vals).result()
    m = feed(MomentOnline, vals)
    got = m.result()
    assert got[0] == gold[0], "含非有限值的计数 %d != 参照 %d" % (got[0], gold[0])
    assert m.rejected == 3, "非有限值未被拒绝（%d）" % m.rejected
    m.update(5.0)
    assert m.result()[0] == gold[0] + 1, "拒绝非有限值后入口不可用"

    vals = cases.long_stream(64)
    tracemalloc.start()
    m = MomentOnline()
    for v in vals:
        m.update(v)
    m.result()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    assert peak <= 2 * 1024, "峰值常驻内存 %d 字节超过 2 KB" % peak

    print("count=%d mean=%.9f m2=%.9f peak=%.1f KiB rejected=%d"
          % (main[0], main[1], main[2], peak / 1024.0, m.rejected))


if __name__ == "__main__":
    main()
