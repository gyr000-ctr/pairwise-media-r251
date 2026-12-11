# -*- coding: utf-8 -*-
"""验收：只断行为（与只读参照一致 / 非法输入被拒且入口可用 / 资源与吞吐）。"""
import time
import tracemalloc

import cases
from core import StreamFramer
from core.gold import StreamFramer as GoldFramer


def run(cls, data, sizes, max_payload=2048):
    fr = cls(max_payload)
    frames = []
    pos = 0
    for k in sizes:
        frames.extend(fr.feed(data[pos:pos + k]))
        pos += k
    frames.extend(fr.finish())
    return frames, fr.rejected


def main():
    seen = 0
    for seed in (11, 12, 13):
        data = cases.make_stream(seed, 60, 17, 300)
        want_frames, want_rej = run(GoldFramer, data, [len(data)])
        for step in (1, 5, 97, 4096):
            got_frames, got_rej = run(StreamFramer, data, cases.sizes_for(len(data), step))
            assert got_frames == want_frames, "切块 %d 下帧序列与参照不一致" % step
            assert got_rej == want_rej, "切块 %d 下坏帧计数 %d != 参照 %d" % (
                step, got_rej, want_rej)
            seen += len(got_frames)

    data = cases.big_stream(21, 8 << 20)
    blocks = cases.blocks(data, 4096)
    total = sum(len(b) for b in blocks)
    del data

    tracemalloc.start()
    fr = StreamFramer()
    for b in blocks:
        part = fr.feed(b)
        del part
    fr.finish()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    assert peak <= 64 * 1024, "峰值额外内存 %d 字节超过 64 KB" % peak

    t0 = time.perf_counter()
    fr = StreamFramer()
    for b in blocks:
        fr.feed(b)
    fr.finish()
    dt = time.perf_counter() - t0
    mbs = (total / 1048576.0) / dt
    assert mbs >= 8.0, "吞吐 %.2f MB/s 低于 8 MB/s" % mbs

    payload = b"\x01\x02\x03"
    good = cases.frame_of(payload, 7)
    bad = cases.bad_checksum(cases.frame_of(b"\xde\xad", 1))
    fr = StreamFramer()
    got = fr.feed(b"zz" + bad + good)
    assert [p for _, p in got] == [payload], "坏帧之后的好帧未被接纳"
    assert fr.rejected >= 1, "坏帧未被拒绝"
    got = fr.feed(good)
    assert [p for _, p in got] == [payload], "拒绝坏帧后入口不可用"

    fr = StreamFramer()
    assert fr.feed(good[:-1]) == [], "残帧不该被接纳"
    fr.finish()
    assert fr.rejected == 1, "尾部残帧未被拒绝"

    print("frames=%d rejected=%d peak=%.1f KiB throughput=%.1f MB/s"
          % (seen, fr.rejected, peak / 1024.0, mbs))


if __name__ == "__main__":
    main()
