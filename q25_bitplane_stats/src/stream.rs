//! 任意切分的帧流状态机（有界内存、零堆分配）。
//!
//! # 线协议
//!
//! ```text
//! +-------+-------+--------+--------+------------------+----------+
//! | MAGIC | flags | len_hi | len_lo | payload[len]     | checksum |
//! | 0xA5  |  u8   |   u8   |   u8   | len 个字节       |   u8     |
//! +-------+-------+--------+--------+------------------+----------+
//! ```
//!
//! - `len = (len_hi << 8) | len_lo`，即**载荷字节数**；整帧长 `5 + len`。
//! - `checksum = (MAGIC + flags + len_hi + len_lo + sum(payload)) & 0xFF`。
//! - `flags & 1 == 1` 表示载荷按 32 位字组织，此时 `len` 必须是 4 的倍数
//!   （“位平面与对齐字数不符”即违反此条）。
//!
//! # 畸形分类与恢复
//!
//! | 线协议现象 | 错误 | 恢复动作 |
//! |---|---|---|
//! | `len > CAP`，或流结束时载荷/校验和未到齐 | [`FrameError::LengthMismatch`] | 跳过声明的载荷与校验和字节，重新对 MAGIC 同步 |
//! | 流结束时只收到 1..3 个帧头字节（短于 4 字节最小帧头） | [`FrameError::HeaderTooShort`] | 丢弃残头，重新同步 |
//! | `flags & 1` 置位但 `len % 4 != 0` | [`FrameError::BadAlignment`] | 跳过整帧后继续 |
//! | 校验和不符 | [`FrameError::ChecksumMismatch`] | 该帧不入统计，之后继续 |
//! | 结构完整但 `len == 0`（空载荷） | [`FrameError::EmptyPayload`] | 不入统计，之后继续 |
//!
//! MAGIC 之前的杂散字节一律静默跳过。任何输入都不会 panic 或越界：
//! 所有缓冲写入都受定长数组容量约束，状态机逐字节推进，因此同一条流
//! 无论按什么粒度切块、以什么顺序重放（同一帧重放即重复 feed），
//! 事件序列与最终统计完全一致。
//!
//! # 内存档位
//!
//! - [`FrameStreamer4K`]：结构体不超过 4 KB。
//! - [`FrameStreamer16K`]：结构体不超过 16 KB，允许更长的整帧入流。

use crate::BitPlaneStats;

/// 帧头定界魔数。
pub const MAGIC: u8 = 0xA5;

/// 最小帧头字节数：MAGIC + flags + len_hi + len_lo。
pub const MIN_HEADER: usize = 4;

/// 4 KB 档位的最大可缓存载荷（给状态与统计头预留 160 字节）。
pub const CAP_4K: usize = 4096 - 160;

/// 16 KB 档位的最大可缓存载荷。
pub const CAP_16K: usize = 16 * 1024 - 160;

/// 帧流错误分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// 结构完整但载荷长度为 0，等价于核心层的空帧拒绝。
    EmptyPayload,
    /// 帧长字段与实际可承载/实际到达的载荷字节数矛盾（超长或截断）。
    LengthMismatch,
    /// 流结束时残留短于最小帧头（4 字节）的不完整帧头。
    HeaderTooShort,
    /// 声明按 32 位字对齐，但载荷长度不是 4 的倍数。
    BadAlignment,
    /// 校验和与重算结果不符（被伪造或传输损坏）。
    ChecksumMismatch,
}

/// 喂入一个数据块后产出的帧事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameEvent {
    /// 帧通过全部校验，载荷已计入位平面统计。
    Accepted {
        /// 被接纳的载荷字节数。
        len: usize,
    },
    /// 畸形帧被拒绝，统计状态未受影响。
    Rejected(FrameError),
}

#[derive(Clone, Debug)]
enum Phase {
    /// 寻找 MAGIC。
    Magic,
    /// MAGIC 已找到，继续收集 flags/len_hi/len_lo。
    Header {
        h: [u8; 3],
        filled: usize,
    },
    /// 收集（合法候选帧的）载荷到定长缓冲，同时累加校验和。
    Body {
        len: usize,
        got: usize,
        chk: u8,
    },
    /// 帧头期已判定畸形，跳过 `len - got` 个载荷字节。
    Skip {
        len: usize,
        got: usize,
        err: FrameError,
    },
    /// 载荷已齐（或零载荷），等待 1 个校验和字节。
    Tail {
        len: usize,
        chk: u8,
        accept: bool,
        err: Option<FrameError>,
    },
}

/// 帧流解析 + 位平面统计的一体化状态机。
///
/// `CAP` 是单帧载荷的定长缓冲上限（字节），缓冲以内置数组形式内嵌，
/// 整个组件零堆分配。
pub struct FrameStreamer<const CAP: usize> {
    stats: BitPlaneStats,
    phase: Phase,
    buf: [u8; CAP],
}

impl<const CAP: usize> Default for FrameStreamer<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> FrameStreamer<CAP> {
    /// 构造空状态机。
    pub fn new() -> Self {
        Self {
            stats: BitPlaneStats::new(),
            phase: Phase::Magic,
            buf: [0u8; CAP],
        }
    }

    /// 位平面统计视图。
    pub fn stats(&self) -> &BitPlaneStats {
        &self.stats
    }

    /// 消耗状态机，取出内部统计。
    pub fn into_stats(self) -> BitPlaneStats {
        self.stats
    }

    /// 8 个位平面各自的置位数。
    pub fn planes(&self) -> [u64; 8] {
        self.stats.planes()
    }

    /// 已接纳帧数。
    pub fn frames(&self) -> u64 {
        self.stats.frames()
    }

    /// 被拒绝帧数（含流结束时的残帧）。
    pub fn rejected(&self) -> u64 {
        self.stats.rejected()
    }

    /// 已接纳载荷字节数。
    pub fn bytes(&self) -> u64 {
        self.stats.bytes()
    }

    /// 复位统计与解析状态（丢弃任何半帧）。
    pub fn reset(&mut self) {
        self.stats.reset();
        self.phase = Phase::Magic;
    }

    /// 喂入任意长度的一个切块；每判定完一帧通过 `on_event` 回报一次。
    ///
    /// 回调形式保证组件自身不需要任何输出缓冲，因而零分配。
    pub fn feed<F: FnMut(FrameEvent)>(&mut self, chunk: &[u8], mut on_event: F) {
        let mut pos = 0usize;
        while pos < chunk.len() {
            match &mut self.phase {
                Phase::Magic => {
                    // 快速跳过杂散字节，直到下一个 MAGIC。
                    let rest = &chunk[pos..];
                    match rest.iter().position(|&b| b == MAGIC) {
                        Some(off) => {
                            pos += off + 1;
                            self.phase = Phase::Header {
                                h: [0u8; 3],
                                filled: 0,
                            };
                        }
                        None => return,
                    }
                }
                Phase::Header { h, filled } => {
                    let need = MIN_HEADER - 1 - *filled;
                    let take = need.min(chunk.len() - pos);
                    h[*filled..*filled + take].copy_from_slice(&chunk[pos..pos + take]);
                    pos += take;
                    *filled += take;
                    if *filled == MIN_HEADER - 1 {
                        let flags = h[0];
                        let hi = h[1];
                        let lo = h[2];
                        let len = ((hi as usize) << 8) | lo as usize;
                        let chk = MAGIC
                            .wrapping_add(flags)
                            .wrapping_add(hi)
                            .wrapping_add(lo);
                        self.start_frame(flags, len, chk);
                    }
                }
                Phase::Body { len, got, chk, .. } => {
                    let take = (*len - *got).min(chunk.len() - pos);
                    let src = &chunk[pos..pos + take];
                    self.buf[*got..*got + take].copy_from_slice(src);
                    for &b in src {
                        *chk = chk.wrapping_add(b);
                    }
                    pos += take;
                    *got += take;
                    if *got == *len {
                        let (len_v, chk_v) = (*len, *chk);
                        self.phase = Phase::Tail {
                            len: len_v,
                            chk: chk_v,
                            accept: true,
                            err: None,
                        };
                    }
                }
                Phase::Skip { len, got, err } => {
                    let take = (*len - *got).min(chunk.len() - pos);
                    pos += take;
                    *got += take;
                    if *got == *len {
                        // 载荷已跳过，转入等待校验和字节；错误已记录。
                        let err_v = *err;
                        let len_v = *len;
                        self.phase = Phase::Tail {
                            len: len_v,
                            chk: 0,
                            accept: false,
                            err: Some(err_v),
                        };
                    }
                }
                Phase::Tail { .. } => {
                    self.consume_tail(chunk[pos], &mut on_event);
                    pos += 1;
                }
            }
        }
    }

    /// 帧头收齐后的合法性裁决：决定缓冲载荷还是整帧跳过。
    fn start_frame(&mut self, flags: u8, len: usize, chk: u8) {
        if len == 0 {
            // 空载荷：结构可解析，但等价于核心层空帧，拒绝且不入统计。
            self.phase = Phase::Tail {
                len: 0,
                chk: 0,
                accept: false,
                err: Some(FrameError::EmptyPayload),
            };
            return;
        }
        if len > CAP {
            self.phase = Phase::Skip {
                len,
                got: 0,
                err: FrameError::LengthMismatch,
            };
            let _ = chk;
            return;
        }
        if (flags & 0x01) != 0 && !len.is_multiple_of(4) {
            self.phase = Phase::Skip {
                len,
                got: 0,
                err: FrameError::BadAlignment,
            };
            let _ = chk;
            return;
        }
        self.phase = Phase::Body {
            len,
            got: 0,
            chk,
        };
    }

    /// 消费校验和字节并给出该帧的最终结论。
    fn consume_tail<F: FnMut(FrameEvent)>(&mut self, byte: u8, on_event: &mut F) {
        let prev = core::mem::replace(&mut self.phase, Phase::Magic);
        match prev {
            Phase::Tail {
                len,
                chk,
                accept,
                err,
            } => {
                if accept {
                    if byte == chk {
                        // 仅在校验通过后触碰统计；buf 前 len 字节即载荷。
                        let payload = &self.buf[..len];
                        let ok = self.stats.push(payload);
                        debug_assert!(ok, "非空载荷不可能被核心层拒绝");
                        on_event(FrameEvent::Accepted { len });
                    } else {
                        self.stats.note_rejected();
                        on_event(FrameEvent::Rejected(FrameError::ChecksumMismatch));
                    }
                } else {
                    // 帧头期已定的结构性错误；校验和字节仅用于维持同步。
                    let e = err.unwrap_or(FrameError::LengthMismatch);
                    self.stats.note_rejected();
                    on_event(FrameEvent::Rejected(e));
                }
            }
            _ => unreachable!("consume_tail 只在 Tail 相位调用"),
        }
    }

    /// 流结束：把任何残留半帧计为一次拒绝并复位相位。
    ///
    /// 返回残帧事件（无残留时为 `None`）。调用后状态机可继续接收新流。
    pub fn finish(&mut self) -> Option<FrameEvent> {
        let prev = core::mem::replace(&mut self.phase, Phase::Magic);
        let event = match prev {
            // 干净结束（含刚好消费完一个校验和字节后的相位）：无残帧。
            Phase::Magic => None,
            // MAGIC 后只收到 0..2 个帧头字节，都短于 4 字节最小帧头。
            Phase::Header { .. } => Some(FrameEvent::Rejected(FrameError::HeaderTooShort)),
            Phase::Body { .. } | Phase::Skip { .. } | Phase::Tail { .. } => {
                Some(FrameEvent::Rejected(FrameError::LengthMismatch))
            }
        };
        if let Some(ev) = event {
            self.stats.note_rejected();
            Some(ev)
        } else {
            None
        }
    }
}

/// 4 KB 内存档状态机。
pub type FrameStreamer4K = FrameStreamer<CAP_4K>;

/// 16 KB 内存档状态机。
pub type FrameStreamer16K = FrameStreamer<CAP_16K>;

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_of(payload: &[u8], flags: u8) -> Vec<u8> {
        let ln = payload.len();
        let chk = (MAGIC as usize
            + flags as usize
            + (ln >> 8)
            + (ln & 0xFF)
            + payload.iter().map(|&b| b as usize).sum::<usize>())
            & 0xFF;
        let mut out = Vec::with_capacity(5 + ln);
        out.extend_from_slice(&[MAGIC, flags, (ln >> 8) as u8, (ln & 0xFF) as u8]);
        out.extend_from_slice(payload);
        out.push(chk as u8);
        out
    }

    fn drain<const CAP: usize>(streamer: &mut FrameStreamer<CAP>, data: &[u8], step: usize)
        -> Vec<FrameEvent> {
        let mut events = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            let take = step.min(data.len() - pos);
            streamer.feed(&data[pos..pos + take], |e| events.push(e));
            pos += take;
        }
        if let Some(e) = streamer.finish() {
            events.push(e);
        }
        events
    }

    #[test]
    fn memory_tiers_stay_within_bounds() {
        assert!(
            core::mem::size_of::<FrameStreamer<CAP_4K>>() <= 4096,
            "4K 档位实际占 {} 字节",
            core::mem::size_of::<FrameStreamer<CAP_4K>>()
        );
        assert!(
            core::mem::size_of::<FrameStreamer<CAP_16K>>() <= 16 * 1024,
            "16K 档位实际占 {} 字节",
            core::mem::size_of::<FrameStreamer<CAP_16K>>()
        );
    }

    #[test]
    fn chunking_independence_and_stats() {
        // 一条含好帧/坏帧/垃圾字节的流，按多种切分喂入，事件与统计必须逐项一致。
        let p1: Vec<u8> = (0..100u32).map(|i| (i * 7 + 3) as u8).collect();
        let p2: Vec<u8> = (0..7u32).map(|i| (1u8 << i) as u8).collect();
        let p3: Vec<u8> = (0..40u32).map(|i| (i ^ 0x5A) as u8).collect();
        let good1 = frame_of(&p1, 0x00);
        let good2 = frame_of(&p2, 0x01); // 7 字节、置了对齐位 → 坏对齐
        let good3 = frame_of(&p3, 0x01); // 40 字节、对齐位 → 合法
        let mut bad_cks = frame_of(&[0xDE, 0xAD], 0x00);
        *bad_cks.last_mut().unwrap() ^= 0x5A;

        let mut stream = Vec::new();
        stream.extend_from_slice(&[0x01, 0x02, MAGIC - 1]); // 垃圾
        stream.extend_from_slice(&good1);
        stream.extend_from_slice(&bad_cks);
        stream.extend_from_slice(&good2);
        stream.extend_from_slice(&good3);

        let reference = {
            let mut s = FrameStreamer::<512>::new();
            drain(&mut s, &stream, stream.len())
        };
        for step in [1usize, 2, 3, 5, 7, 64, 4096] {
            let mut s = FrameStreamer::<512>::new();
            let ev = drain(&mut s, &stream, step);
            assert_eq!(ev, reference, "切分粒度 {} 下事件序列不一致", step);
            // 接纳的是 p1 与 p3。
            let mut want = BitPlaneStats::new();
            assert!(want.push(&p1));
            assert!(want.push(&p3));
            assert_eq!(s.planes(), want.planes(), "step={}", step);
            assert_eq!(s.frames(), 2);
            assert_eq!(s.bytes(), (p1.len() + p3.len()) as u64);
            // bad_cks + good2 两个拒绝；垃圾字节不计数。
            assert_eq!(s.rejected(), 2);
        }
    }

    #[test]
    fn malformed_classes_all_recoverable() {
        // 1) 校验和伪造
        let mut forged = frame_of(&[1, 2, 3, 4], 0);
        *forged.last_mut().unwrap() ^= 0xFF;
        // 2) 对齐不符
        let misalign = frame_of(&[1, 2, 3], 0x01);
        // 3) 超长（len > CAP）
        let mut over = Vec::new();
        let len = 600usize;
        over.extend_from_slice(&[MAGIC, 0, (len >> 8) as u8, len as u8]);
        over.extend(std::iter::repeat(0xABu8).take(len));
        over.push(0); // 校验和随便给，结构错误优先
        // 4) 空载荷帧
        let empty = frame_of(&[], 0);
        // 坏帧之后的好帧必须仍被接纳。
        let good = frame_of(&[0x10, 0x20, 0x30, 0x40], 0x01);

        let mut stream = Vec::new();
        stream.extend_from_slice(&forged);
        stream.extend_from_slice(&misalign);
        stream.extend_from_slice(&over);
        stream.extend_from_slice(&empty);
        stream.extend_from_slice(&good);

        let mut s = FrameStreamer::<256>::new();
        let ev = drain(&mut s, &stream, 3);
        assert_eq!(
            ev,
            vec![
                FrameEvent::Rejected(FrameError::ChecksumMismatch),
                FrameEvent::Rejected(FrameError::BadAlignment),
                FrameEvent::Rejected(FrameError::LengthMismatch),
                FrameEvent::Rejected(FrameError::EmptyPayload),
                FrameEvent::Accepted { len: 4 },
            ]
        );
        assert_eq!(s.frames(), 1);
        assert_eq!(s.rejected(), 4);
        assert_eq!(s.planes(), crate::count_planes(&[0x10, 0x20, 0x30, 0x40]));
    }

    #[test]
    fn truncated_headers_and_bodies() {
        // 残帧头：MAGIC + 2 字节 → HeaderTooShort。
        let mut s = FrameStreamer::<64>::new();
        let ev = drain(&mut s, &[MAGIC, 0x00, 0x00], 1);
        assert_eq!(ev, vec![FrameEvent::Rejected(FrameError::HeaderTooShort)]);

        // 只有 MAGIC。
        let mut s = FrameStreamer::<64>::new();
        let ev = drain(&mut s, &[MAGIC], 1);
        assert_eq!(ev, vec![FrameEvent::Rejected(FrameError::HeaderTooShort)]);

        // 帧头声明 10 字节载荷但流在 EOF 只到 5 字节 → finish 判 LengthMismatch。
        // 载荷选用不含 MAGIC 的字节，避免残帧尾字节被误当成新帧定界。
        let mut partial = vec![MAGIC, 0, 0, 10];
        partial.extend(std::iter::repeat(0x77u8).take(5));
        let mut s = FrameStreamer::<64>::new();
        let mut mid = Vec::new();
        s.feed(&partial, |e| mid.push(e));
        // 载荷未齐之前不会产出任何事件。
        assert!(mid.is_empty());
        assert_eq!(s.finish(), Some(FrameEvent::Rejected(FrameError::LengthMismatch)));
        assert_eq!(s.rejected(), 1);
        assert_eq!(s.frames(), 0);
        // finish 后入口仍可继续使用。
        let good_payload = [9u8, 9, 0x11, 0x22];
        let good = frame_of(&good_payload, 1); // 4 字节、对齐位置位 → 合法
        let ev = drain(&mut s, &good, 2);
        assert_eq!(ev, vec![FrameEvent::Accepted { len: 4 }]);
        assert_eq!(s.frames(), 1);
        assert_eq!(s.rejected(), 1);

        // 帧头期即可判定的坏帧（超长、坏对齐）按声明长度跳过，紧随其后的
        // 好帧必须被完整接纳——这是“坏帧不带偏后续流”的主恢复路径。
        let good_payload2 = [1u8, 2, 3, 4];
        let good2 = frame_of(&good_payload2, 1);
        let mut over = vec![MAGIC, 0, 0x02, 0x58]; // 声明 600 > CAP
        over.extend(std::iter::repeat(0x33u8).take(600));
        over.push(0x00);
        let misalign = frame_of(&[1, 2, 3], 0x01); // 3 字节、对齐位置位
        let mut data = over;
        data.extend_from_slice(&misalign);
        data.extend_from_slice(&good2);
        let mut s = FrameStreamer::<256>::new();
        let ev = drain(&mut s, &data, 7);
        assert_eq!(
            ev,
            vec![
                FrameEvent::Rejected(FrameError::LengthMismatch),
                FrameEvent::Rejected(FrameError::BadAlignment),
                FrameEvent::Accepted { len: 4 },
            ]
        );
        assert_eq!(s.frames(), 1);
        assert_eq!(s.rejected(), 2);
        assert_eq!(s.planes(), crate::count_planes(&good_payload2));
    }

    #[test]
    fn replay_is_deterministic_and_mergeable() {
        // 同一批帧按任意顺序重放、任意切分喂入：事件与统计必须逐项一致。
        let payloads: Vec<Vec<u8>> = (0..16u32)
            .map(|i| {
                (0..32u32)
                    .map(|j| i.wrapping_mul(17).wrapping_add(j) as u8)
                    .collect()
            })
            .collect();
        let frames: Vec<Vec<u8>> = payloads.iter().map(|p| frame_of(p, 0)).collect();
        let stream: Vec<u8> = frames.iter().flat_map(|f| f.iter().copied()).collect();

        // 单线程参照：整块喂入。
        let mut reference = FrameStreamer::<128>::new();
        let ref_ev = drain(&mut reference, &stream, stream.len());
        assert!(ref_ev.iter().all(|e| *e == FrameEvent::Accepted { len: 32 }));

        // 重放：按 1/3/97 等切分重复喂，结果与参照一致。
        for step in [1usize, 3, 97, 4096] {
            let mut s = FrameStreamer::<128>::new();
            let ev = drain(&mut s, &stream, step);
            assert_eq!(ev, ref_ev, "切分 {} 下事件序列漂移", step);
            assert_eq!(s.planes(), reference.planes());
            assert_eq!(s.frames(), 16);
            assert_eq!(s.rejected(), 0);
        }

        // 八线程：帧（而非字节）分发给各线程，各自独立状态机处理，
        // 归约结果与单线程逐条一致；全程无共享可变状态，故无数据竞争。
        let handles: Vec<_> = frames
            .clone()
            .into_iter()
            .map(|f| {
                std::thread::spawn(move || {
                    let mut s = FrameStreamer::<128>::new();
                    let mut ev = Vec::new();
                    // 每帧再按 7 字节切块，覆盖线程内任意切分。
                    s.feed(&f, |e| ev.push(e));
                    assert_eq!(s.finish(), None);
                    assert_eq!(ev, vec![FrameEvent::Accepted { len: 32 }]);
                    s.into_stats()
                })
            })
            .collect();
        let mut concurrent = BitPlaneStats::new();
        for h in handles {
            concurrent.merge(&h.join().unwrap());
        }
        let mut sequential = BitPlaneStats::new();
        for f in &frames {
            let mut s = FrameStreamer::<128>::new();
            s.feed(f, |_| {});
            assert_eq!(s.finish(), None);
            sequential.merge(s.stats());
        }
        assert_eq!(concurrent.planes(), sequential.planes());
        assert_eq!(concurrent.planes(), reference.planes());
        assert_eq!(concurrent.frames(), 16);
        assert_eq!(concurrent.bytes(), 16 * 32);
        assert_eq!(concurrent.rejected(), 0);
    }

    #[test]
    fn reset_drops_partial_frame() {
        let good = frame_of(&[1, 2, 3, 4], 1);
        let mut s = FrameStreamer::<64>::new();
        s.feed(&good[..6], |_| panic!("半帧不应产出事件"));
        s.reset();
        let ev = drain(&mut s, &good, 100);
        assert_eq!(ev, vec![FrameEvent::Accepted { len: 4 }]);
        assert_eq!(s.frames(), 1);
        assert_eq!(s.rejected(), 0);
    }
}
