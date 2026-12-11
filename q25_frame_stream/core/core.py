# -*- coding: utf-8 -*-
"""流式帧解析组件。

线上帧格式（顺序排列，字段间无空隙）：

    0xA5 | flags(1 字节) | length(2 字节, 大端) | payload(length 字节) | chk(1 字节)

chk = (0xA5 + flags + length 高低字节 + payload 各字节之和) & 0xFF。
length 不得超过构造参数 max_payload（默认 2048）。

调用方把同一段流按任意字节数切成若干块依次传入 feed()，结束后调用 finish()。
"""
import re

MAGIC = 0xA5


class StreamFramer:
    """任意切分可续、乱序重放可判的帧状态机。

    语义与只读参照逐字节一致：从当前位置起查找 0xA5，读 4 字节帧头，
    帧长超限则计入 rejected 并前移 1 字节重新同步；帧体尚不完整则保留待续；
    校验和不符同样计入 rejected 并前移 1 字节。只有完整且校验通过的帧
    才计入 accepted 并从 __init__ 起逐条返回 (flags, payload)。

    实现只保留未消费的尾部字节，因此额外内存与切块粒度无关（≈ 一块大小）。
    数据面全部通过 C 层的 bytes.find / bytes.count / sum 推进，避免逐字节
    Python 循环；帧长超限时用预编译模式一次跳到下一个「帧长可能合法」的
    0xA5，期间被跳过的坏帧头用 bytes.count 一次计数，因此即使整段都是
    0xA5 也不会退化成逐字节解释执行。

    线程模型：实例之间不共享任何可变状态（正则对象只读），每个线程各持
    一个实例即可并发处理且结果与单线程逐条一致；`feed`/`finish` 本身按
    「单读者顺序调用」设计，同一实例被多线程同时调用需调用方加锁。
    """

    __slots__ = ('_max', '_skip', '_buf', '_done', 'rejected', 'accepted')

    def __init__(self, max_payload=2048):
        self._max = int(max_payload)
        self._buf = b""
        self._done = False
        self.rejected = 0
        self.accepted = 0
        mp = self._max
        # 帧长合法 <=> 帧头的高字节 hi <= mp>>8，且当 hi == mp>>8 时低字节
        # <= mp&0xFF。跳过模式只按 hi 上界筛（hi 恰在边界时的低字节校验
        # 交给下一轮循环，不合法照样 rejected，等价性不受影响）。
        if mp >= 0xFFFF:
            self._skip = None   # 任何 16 位帧长都合法，不会走跳过分支
        else:
            hi = mp >> 8 if mp >= 0 else 0
            if hi < 0xFF:
                # 0xA5 | flags(任意) | 帧长高字节(0..hi) 之后才可能合法。
                self._skip = re.compile(
                    b'\\xA5[\\x00-\\xff][\\x00-\\x' + format(hi, '02x').encode()
                    + b']')
            else:
                # 高字节全范围都可疑，匹配任意 0xA5 一次定位、批量计数。
                self._skip = re.compile(b'\\xA5')

    def feed(self, chunk):
        """接纳一块字节，返回本次新判出的帧列表，元素为 (flags, payload)。"""
        if self._done:
            raise ValueError("feed() 在 finish() 之后不可调用")
        if not isinstance(chunk, (bytes, bytearray, memoryview)):
            self.rejected += 1
            return []
        # 输入为 bytes 且无待续尾部时直接复用（不复制）；尾部只留未消费字节。
        if type(chunk) is not bytes:
            chunk = bytes(chunk)
        buf = chunk if not self._buf else self._buf + chunk
        out = []
        pos = 0
        n = len(buf)
        limit = n - 3            # pos < limit 时帧头 4 字节完整
        max_p = self._max
        find = buf.find
        skip = self._skip
        skip_search = skip.search if skip is not None else None
        while True:
            pos = find(MAGIC, pos)
            if pos < 0:
                pos = n
                break
            if pos >= limit:
                # 帧头尚未完整，保留尾部等待后续块。
                break
            ln = (buf[pos + 2] << 8) | buf[pos + 3]
            if ln > max_p:
                self.rejected += 1
                # 跳到区间内下一个「帧长可能合法」的帧头；区间内其余
                # 0xA5 必然超限，一次计数即可与逐字节拒绝等价。
                # 形态匹配窗口可越过 limit（帧头中间的那 3 字节仍然存在），
                # 但只接受起点 < limit 的结果；起点 >= limit 属于「帧头不完整」
                # 的尾部，留给下一块。
                m = skip_search(buf, pos + 1, n) if skip_search else None
                if m is None or m.start() >= limit:
                    self.rejected += buf.count(MAGIC, pos + 1, limit)
                    pos = find(MAGIC, limit)
                    if pos < 0:
                        pos = n
                    break
                q = m.start()
                self.rejected += buf.count(MAGIC, pos + 1, q)
                pos = q
                continue
            end = pos + 5 + ln
            if end > n:
                # 帧体尚未完整，保留尾部等待后续块。
                break
            chk = MAGIC + buf[pos + 1] + (ln >> 8) + (ln & 0xFF)
            if ((chk + sum(buf[pos + 4:end - 1])) & 0xFF) != buf[end - 1]:
                self.rejected += 1
                pos += 1
                continue
            out.append((buf[pos + 1], buf[pos + 4:end - 1]))
            self.accepted += 1
            pos = end
        self._buf = buf[pos:] if pos < n else b""
        return out

    def finish(self):
        """结束输入，返回剩余帧列表；残帧计入 rejected。"""
        self._done = True
        if self._buf:
            self.rejected += 1
            self._buf = b""
        return []
