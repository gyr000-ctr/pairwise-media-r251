# -*- coding: utf-8 -*-
"""在线统计不变量组件（桩）。

result() 返回三元组 (count, mean, m2)：

    count  已接纳的样本数
    mean   样本均值
    m2     二阶中心矩 Σ(x-mean)²

非有限值（NaN、正负无穷）不计入统计，计入 rejected。
merge(other) 把两个独立累计的状态并成一个，结果应与“把这些样本按同一顺序喂给单个状态”一致。
"""


class MomentOnline:
    def __init__(self):
        raise NotImplementedError

    def update(self, x):
        raise NotImplementedError

    def merge(self, other):
        raise NotImplementedError

    def result(self):
        """返回 (count, mean, m2)。"""
        raise NotImplementedError
