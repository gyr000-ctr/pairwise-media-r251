# -*- coding: utf-8 -*-
"""变长记录合并组件（桩）。

每路记录流是一段字节，记录按 LEB128 编码的无符号变长整数连续排列、数值升序，
记录之间没有分隔符，多路之间的到达顺序任意。

merge() 逐个产出所有路由小到大的记录（重复值按原样全部产出）。
编码不合法或尾部被切断的记录计入 rejected，且不影响其余记录。
"""


class VarintMerger:
    def __init__(self):
        raise NotImplementedError

    def add_run(self, data):
        """加入一路记录流（字节）。"""
        raise NotImplementedError

    def merge(self):
        """产出合并后的记录值（升序）。"""
        raise NotImplementedError
