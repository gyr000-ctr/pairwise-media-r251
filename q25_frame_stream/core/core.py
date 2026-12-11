# -*- coding: utf-8 -*-
"""流式帧解析组件（桩）。

线上帧格式（顺序排列，字段间无空隙）：

    0xA5 | flags(1 字节) | length(2 字节, 大端) | payload(length 字节) | chk(1 字节)

chk = (0xA5 + flags + length 高低字节 + payload 各字节之和) & 0xFF。
length 不得超过构造参数 max_payload（默认 2048）。

调用方把同一段流按任意字节数切成若干块依次传入 feed()，结束后调用 finish()。
"""


class StreamFramer:
    def __init__(self, max_payload=2048):
        raise NotImplementedError

    def feed(self, chunk):
        """接纳一块字节，返回本次新判出的帧列表，元素为 (flags, payload)。"""
        raise NotImplementedError

    def finish(self):
        """结束输入，返回剩余帧列表；残帧计入 rejected。"""
        raise NotImplementedError
