# -*- coding: utf-8 -*-
"""验收：只断行为（与只读参照一致 / 非法输入被拒且入口可用 / 资源）。"""
import tracemalloc

import cases
from core import ShardAccumulator
from core.gold import ShardAccumulator as GoldAccumulator


def feed(cls, blocks):
    acc = cls()
    for b in blocks:
        acc.push(b)
    return acc.finish(), acc


def main():
    for seed, cut in ((31, 3), (32, 7), (33, 64)):
        data = cases.encode(cases.adversarial(seed))
        want, _ = feed(GoldAccumulator, [data])
        for step in (cut, 4096):
            got, acc = feed(ShardAccumulator, cases.blocks(data, step))
            assert got[0] == want[0], "计数 %d != 参照 %d" % (got[0], want[0])
            assert got[2] == want[2] and got[3] == want[3], "极值 %r != 参照 %r" % (got[2:], want[2:])
            err = abs(got[1] - want[1]) / max(1.0, abs(want[1]))
            assert err <= 1e-12, "求和相对误差 %.3e 超过 1e-12" % err
    main_count, main_total = got[0], got[1]

    data = cases.encode(cases.mixed(41))
    data += b"\x01\x02\x03"
    want, _ = feed(GoldAccumulator, [data])
    got, acc = feed(ShardAccumulator, cases.blocks(data, 5))
    assert got[0] == want[0], "含非有限值的计数 %d != 参照 %d" % (got[0], want[0])
    assert got[2] == want[2] and got[3] == want[3], "含非有限值的极值与参照不一致"
    assert acc.rejected >= 4, "非有限值与残片未被拒绝"

    data = cases.encode(cases.noise_stream(51))
    blocks = cases.blocks(data, 1024)
    tracemalloc.start()
    acc = ShardAccumulator()
    for b in blocks:
        acc.push(b)
    acc.finish()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    assert peak <= 16 * 1024, "峰值额外内存 %d 字节超过 16 KB" % peak

    acc = ShardAccumulator()
    acc.push(cases.encode((1.0, 2.0)))
    acc.push(b"\x00\x00")
    acc.finish()
    got = acc.snapshot()
    assert got[0] == 2 and abs(got[1] - 3.0) <= 1e-12, "残片后入口不可用"
    assert acc.rejected == 1, "残片未被拒绝"

    print("count=%d total=%.9f peak=%.1f KiB rejected=%d"
          % (main_count, main_total, peak / 1024.0, acc.rejected))


if __name__ == "__main__":
    main()
