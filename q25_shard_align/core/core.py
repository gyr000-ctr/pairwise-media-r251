# -*- coding: utf-8 -*-
"""分片数值对齐组件。

上游把同一份小端双精度（float64）数组按任意字节数切块推送，块边界可能落在
一个数值中间，尾部可能只剩若干字节残片。

snapshot() 返回四元组 (count, total, minimum, maximum)：

    count    已接纳的有限值个数
    total    这些值的和
    minimum  最小值（count 为 0 时为 0.0）
    maximum  最大值（count 为 0 时为 0.0）

非有限值（NaN、正负无穷，以及绝对值超过 1e308 的有限值，与只读参照口径一致）
不计入统计，计入 rejected。finish() 时若仍留有不足一个数值的残片，该残片计入
rejected。

实现要点：

- 跨块残片：不足 8 字节的尾部保留在 _tail 中，与下一块拼接后再解码，因此
  任意字节边界切分、任意次重放都不会丢值或错位。
- 精确求和：不保存全部样本，而是按 Shewchuk 部分和算法（与 math.fsum 内部
  相同）增量维护一组互不重叠的部分和；snapshot 时对这些部分和再做一次
  math.fsum，结果与"整段收集后一次 fsum"逐项一致，且峰值额外内存为 O(1)。
  与 CPython fsum 一样，一旦某个前缀的精确和超出 double 范围，即置溢出标记，
  snapshot()/finish() 抛出 OverflowError("intermediate overflow in fsum")，
  与参照在同一位置失败；计数与极值仍照常累计。
- 线程安全：所有可变状态的读写都在同一把锁下进行，八线程并发与单线程
  逐条处理结果一致，无数据竞争。
"""
import math
import struct
import threading

__all__ = ["ShardAccumulator"]

_WIDTH = 8          # float64 字节宽
_FMT = "<d"         # 小端双精度
_HUGE = 1e308       # 与只读参照一致的有限值上限


class ShardAccumulator:
    def __init__(self):
        self._lock = threading.RLock()
        self._tail = b""        # 不足一个数值的残片
        self._partials = []     # Shewchuk 部分和（互不重叠，按指数递增）
        self._overflow = False  # 精确和曾超出 double 范围（同 math.fsum 语义）
        self._min = None
        self._max = None
        self.count = 0
        self.rejected = 0

    def push(self, block):
        """接纳一块任意长度的字节。"""
        with self._lock:
            if not isinstance(block, (bytes, bytearray, memoryview)):
                self.rejected += 1
                return
            data = self._tail + bytes(block)
            usable = len(data) - (len(data) % _WIDTH)
            self._tail = data[usable:]
            if not usable:
                return
            for (v,) in struct.iter_unpack(_FMT, data[:usable]):
                if v != v or v > _HUGE or v < -_HUGE:
                    # NaN / 超限量级：拒绝但不中断
                    self.rejected += 1
                    continue
                self.count += 1
                if self._min is None:
                    self._min = self._max = v
                else:
                    if v < self._min:
                        self._min = v
                    if v > self._max:
                        self._max = v
                if not self._overflow:
                    # 增量 Shewchuk 压缩：把 v 精确并入部分和，
                    # 与 math.fsum 处理序列时的内部步骤完全一致。
                    partials = self._partials
                    i = 0
                    x = v
                    for y in partials:
                        if abs(x) < abs(y):
                            x, y = y, x
                        hi = x + y
                        lo = y - (hi - x)
                        if lo:
                            partials[i] = lo
                            i += 1
                        x = hi
                    if x != 0.0:
                        if x != x or x == math.inf or x == -math.inf:
                            # 有限值并入后得到非有限进位：精确和溢出，
                            # 与 math.fsum 一样在此点判定为中间溢出。
                            self._overflow = True
                            del partials[i:]
                        else:
                            partials[i:] = [x]
                    else:
                        del partials[i:]

    def snapshot(self):
        """返回 (count, total, minimum, maximum)。"""
        with self._lock:
            if not self.count:
                return (0, 0.0, 0.0, 0.0)
            if self._overflow:
                raise OverflowError("intermediate overflow in fsum")
            return (self.count, math.fsum(self._partials),
                    self._min, self._max)

    def finish(self):
        """结束输入，返回最终的四元组。"""
        with self._lock:
            if self._tail:
                self.rejected += 1
                self._tail = b""
            return self.snapshot()
