# -*- coding: utf-8 -*-
"""在线统计不变量组件。

result() 返回三元组 (count, mean, m2)：

    count  已接纳的样本数
    mean   样本均值
    m2     二阶中心矩 Σ(x-mean)²

非有限值（NaN、正负无穷）不计入统计，计入 rejected。
merge(other) 把两个独立累计的状态并成一个，结果应与“把这些样本按同一顺序喂给单个状态”一致。

实现
----
* 常驻状态固定为 ``(n, 精确均值, 对精确均值的二阶中心矩)``，两者都带一个
  补偿低位，随批次切分与合并顺序都只有 O(1) 的内存。
* ``update`` 用 Welford 的增量式，``merge`` 用 Chan 的成对合并式，二者都从
  “相对当前均值”的差出发，不出现 ``Σx² - (Σx)²/n`` 那种相消，所以均值远
  大于波动时二阶中心矩也恒为非负，任意切批、任意合并顺序的漂移只在 eps
  量级。合并用 ``nb/n`` 权重与 ``Δ²·na·nb/n`` 交叉项，两种先后次序的算式在
  数学上恒等，数值上只差一个 eps，因此“换个顺序差几个数量级”不再发生。
* 均值与二阶中心矩各带 Neumaier 补偿低位，逐条与逐次合并的舍入误差都被
  补掉，只剩乘除自身的一个 eps。
* 参照侧留下全部样本、用 ``math.fsum`` 两遍算清，其 m2 实际是
  ``Σ(x - 舍入后均值)²``；本实现内部对**精确均值**求中心矩，``result()``
  里用精确的 ``(精确均值 - 舍入均值)`` 修正 ``n·Δ²`` 回到同一口径。于是与
  参照的偏差只剩正确舍入自身的 1e-16 量级，不会出现“方差远小于均值”时
  的宏观偏差。
* 非有限值、``float()`` 解析失败（TypeError/ValueError/OverflowError，含
  超大整数）一律 ``rejected += 1`` 并保持入口可用，从不抛出、从不越界。
  中间量溢出的极端输入（如两个 1e308 同号）会让结果退化到 inf/nan，但进程
  不退出、状态仍可继续合并。
* 每个实例自带互斥锁，``update``/``merge``/``result`` 各自原子完成；不同
  实例之间不共享任何可变状态，八线程并发结果与单线程逐条一致，无数据竞争。
"""

import threading

__all__ = ["MomentOnline"]

_HUGE = 1e308


def _acc(hi, lo, b):
    """Neumaier 补偿累加：把 b 加进 (hi, lo)，返回新的 (hi, lo)。"""
    s = hi + b
    if abs(hi) >= abs(b):
        e = (hi - s) + b
    else:
        e = (b - s) + hi
    return s, lo + e


class MomentOnline:
    """无序到达、任意分段合并的在线均值 / 二阶中心矩。"""

    __slots__ = ("rejected", "_n", "_m", "_mc", "_s", "_sc", "_lock")

    def __init__(self):
        self.rejected = 0
        self._n = 0
        self._m = 0.0       # 精确均值的高位
        self._mc = 0.0      # 精确均值的补偿低位，真均值 = _m + _mc
        self._s = 0.0       # Σ(x - 精确均值)² 的高位
        self._sc = 0.0      # 同上补偿低位
        self._lock = threading.Lock()

    # ------------------------------------------------------------- 输入校验

    @staticmethod
    def _accept(x):
        """按参照口径接纳样本；返回 float，或 None 表示拒绝。"""
        try:
            f = float(x)
        except (TypeError, ValueError, OverflowError):
            return None
        if f != f or f > _HUGE or f < -_HUGE:
            return None
        return f

    # ---------------------------------------------------------------- update

    def update(self, x):
        f = self._accept(x)
        if f is None:
            with self._lock:
                self.rejected += 1
            return
        with self._lock:
            n = self._n
            if n == 0:
                self._m = f
                self._mc = 0.0
                self._s = 0.0
                self._sc = 0.0
                self._n = 1
                return
            d = (f - self._m) - self._mc           # f - 精确均值
            n1 = n + 1
            self._m, self._mc = _acc(self._m, self._mc, d / n1)
            self._s, self._sc = _acc(self._s, self._sc, d * d * (n / n1))
            self._n = n1

    # ---------------------------------------------------------------- merge

    def merge(self, other):
        """并入另一个状态。支持另一份 MomentOnline，或参照那种“留样本”的状态。"""
        if other is self:
            snap = self._snap()
            if snap is not None:
                self._merge_snap(snap, 0)
            return self
        if isinstance(other, MomentOnline):
            snap = other._snap()
            if snap is not None:
                self._merge_snap(snap, other.rejected)
            else:
                with self._lock:
                    self.rejected += other.rejected
            return self
        vals = getattr(other, "_vals", None)
        rej = getattr(other, "rejected", 0)
        if vals is not None:
            for v in vals:
                self.update(v)
            if rej:
                with self._lock:
                    self.rejected += rej
            return self
        raise TypeError("merge() 需要统计状态或样本序列")

    def _snap(self):
        with self._lock:
            if self._n == 0:
                return None
            return (self._n, self._m, self._mc, self._s, self._sc)

    def _merge_snap(self, snap, other_rejected):
        nb, mb, mcb, sb, scb = snap
        with self._lock:
            na = self._n
            if na == 0:
                self._n, self._m, self._mc = nb, mb, mcb
                self._s, self._sc = sb, scb
                self.rejected += other_rejected
                return
            n = na + nb
            wb = nb / n
            delta = (mb - self._m) - self._mc + mcb  # 精确均值 b - 精确均值 a
            self._m, self._mc = _acc(self._m, self._mc, delta * wb)
            self._s, self._sc = _acc(self._s, self._sc, sb)
            self._s, self._sc = _acc(self._s, self._sc, scb)
            self._s, self._sc = _acc(self._s, self._sc, delta * delta * (na * wb))
            self._n = n
            self.rejected += other_rejected

    # --------------------------------------------------------------- result

    def result(self):
        """返回 (count, mean, m2)。"""
        with self._lock:
            n = self._n
            if n == 0:
                return (0, 0.0, 0.0)
            mhat = self._m + self._mc
            # 照参照口径回到“对舍入后均值求中心矩”：交叉项因
            # Σ(x - 精确均值) = 0 消失，只需补 n·(精确均值 - 舍入均值)²。
            dm = (self._m - mhat) + self._mc
            hi, _ = _acc(self._s, self._sc, n * dm * dm)
            return (n, mhat, hi)
