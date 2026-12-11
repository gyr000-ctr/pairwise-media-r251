# -*- coding: utf-8 -*-
"""变长记录合并组件。

每路记录流是一段字节，记录按 LEB128 编码的无符号变长整数连续排列、数值升序，
记录之间没有分隔符，多路之间的到达顺序任意。

merge() 逐个产出所有路由小到大的记录（重复值按原样全部产出）。
编码不合法或尾部被切断的记录计入 rejected，且不影响其余记录。

实现要点（行为与 core.gold 逐项一致，但不做全量缓存）：
- add_run 只保存调用方字节的引用，零拷贝，峰值额外内存与记录总数无关；
- merge() 为每路维护一个惰性解析游标，用大小为路数 k 的小顶堆做 k 路归并；
- 畸形记录（截断 / 超长 / 越界）的判定与参照 _read 完全相同，只跳过坏记录本身，
  解析始终能向前推进，不会越界也不会死循环；
- 正常语料各路本身升序；若检测到同一路序号倒挂，则退化为参照的全量解码 +
  全局排序（小概率畸形路径，不影响常规路径的内存与吞吐指标）。
"""

import heapq

_LIMIT = 1 << 63
_OK = 0
_TRUNC = 1
_OVER = 2


def _read(data, pos, n):
    """从 data[pos:n] 解码一条 LEB128 无符号整数。

    返回 (value, next_pos, state)，state 取 _OK/_TRUNC/_OVER。
    非 _OK 时 value 为 None。任何一次调用在 pos < n 时至少消费一个字节，
    因此上层循环必然向前推进。
    """
    val = 0
    shift = 0
    while True:
        if pos >= n:
            return None, pos, _TRUNC
        if shift > 63:
            # 已消费 10 个带续位的字节：不消费当前字节，原地交由上层重启解析
            return None, pos, _OVER
        b = data[pos]
        pos += 1
        val |= (b & 0x7F) << shift
        if not (b & 0x80):
            if val >= _LIMIT:
                return None, pos, _OVER
            return val, pos, _OK
        shift += 7


class _Inversion(Exception):
    """同一路内出现序号倒挂，触发全量排序回退路径。

    第一个参数是探测阶段截至异常时已统计的坏记录数（回退路径会全量重新
    计数，该值仅用于避免重复累加）。
    """


class VarintMerger:
    def __init__(self):
        self._runs = []
        self.rejected = 0

    def add_run(self, data):
        """加入一路记录流（bytes / bytearray / memoryview，零拷贝保存）。"""
        if isinstance(data, bytes):
            self._runs.append(data)
        elif isinstance(data, (bytearray, memoryview)):
            self._runs.append(memoryview(data))
        else:
            self.rejected += 1

    def _heap_merge(self):
        """惰性堆归并，逐记录产出 (value)，并在发现同路倒挂时抛 _Inversion。

        不缓存任何记录，额外内存仅为路数 k 的堆与游标数组。
        返回时（正常结束或异常）把本次解码统计的坏记录数累加进 self.rejected
        的职责由调用方按返回路径处理；这里通过返回值给出坏记录计数。
        """
        runs = self._runs
        k = len(runs)
        poss = [0] * k
        heap = []
        push = heapq.heappush
        pop = heapq.heappop
        read = _read
        rej = 0

        for i in range(k):
            data = runs[i]
            n = len(data)
            pos = 0
            prev = None
            while pos < n:
                val, pos, state = read(data, pos, n)
                if state == _OK:
                    if prev is not None and val < prev:
                        raise _Inversion(rej)
                    prev = val
                    push(heap, (val, i, prev))
                    break
                rej += 1
            poss[i] = pos

        while heap:
            val, i, last = pop(heap)
            data = runs[i]
            n = len(data)
            pos = poss[i]
            while pos < n:
                nval, pos, state = read(data, pos, n)
                if state == _OK:
                    # 与该路上一条已产出值比较，而非本次弹出值：多路交错弹出
                    # 时两者可能不同。
                    if nval < last:
                        raise _Inversion(rej)
                    push(heap, (nval, i, nval))
                    break
                rej += 1
            poss[i] = pos
            yield val
        return rej

    def merge(self):
        """产出合并后的记录值（升序），可重复调用。

        先做一遍只校验、不产出的堆归并确认各路自身有序；确认后再跑一遍干净的
        惰性堆归并逐条产出，因此在“确认安全”之前不会向调用方交出任何值，一旦
        发现倒挂可无损切换到参照的全量排序路径。正常路径额外内存 O(k)，与记录
        总数无关；倒挂是畸形输入，回退路径的内存不计入常规指标。

        坏记录计数与参照完全一致：rejected 是单调累加器，add_run 的类型拒绝与
        每次 merge 解码出的坏记录都累加进去，因此重复调用 merge 会重复计数。
        """
        # 第一遍：有序性校验，丢弃全部产出
        probe = self._heap_merge()
        try:
            for _ in probe:
                pass
        except _Inversion:
            # 参照语义：全量解码 + 全局排序，不因倒挂拒绝记录
            vals = []
            brej = 0
            read = _read
            for data in self._runs:
                n = len(data)
                pos = 0
                while pos < n:
                    val, pos, state = read(data, pos, n)
                    if state == _OK:
                        vals.append(val)
                    else:
                        brej += 1
            vals.sort()
            self.rejected += brej
            for v in vals:
                yield v
            return

        # 第二遍：已确认有序，惰性产出；此时不会再触发 _Inversion
        gen = self._heap_merge()
        rej = yield from gen
        self.rejected += rej
