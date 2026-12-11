# -*- coding: utf-8 -*-
"""分片数值对齐组件（桩）。

上游把同一份小端双精度（float64）数组按任意字节数切块推送，块边界可能落在
一个数值中间，尾部可能只剩若干字节残片。

snapshot() 返回四元组 (count, total, minimum, maximum)：

    count    已接纳的有限值个数
    total    这些值的和
    minimum  最小值（count 为 0 时为 0.0）
    maximum  最大值（count 为 0 时为 0.0）

非有限值（NaN、正负无穷）不计入统计，计入 rejected。
finish() 时若仍留有不足一个数值的残片，该残片计入 rejected。
"""


class ShardAccumulator:
    def __init__(self):
        raise NotImplementedError

    def push(self, block):
        """接纳一块任意长度的字节。"""
        raise NotImplementedError

    def snapshot(self):
        """返回 (count, total, minimum, maximum)。"""
        raise NotImplementedError

    def finish(self):
        """结束输入，返回最终的四元组。"""
        raise NotImplementedError
