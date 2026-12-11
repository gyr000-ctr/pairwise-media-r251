//! 位平面统计组件。
//!
//! 灰度帧按字节从左到右送入，字节内第 0 位是低位。组件分别统计 8 个位平面上
//! 为 1 的位数，跨帧累加。空帧非法：[`BitPlaneStats::push`] 返回 `false`、
//! 计入 `rejected`、不改动统计。
//!
//! # 设计约束
//!
//! - 全程零堆分配：计数状态只有定长字段，热路径不构造任何 [`Vec`]/[`Box`]。
//! - 有界内存：结构体本身不足 128 字节，流式包装器
//!   （[`stream::FrameStreamer`]）使用定长数组，分 4 KB / 16 KB 两档。
//! - 热路径按 8 字节字处理：每字一次 8×8 位转置，把每个位平面在 8 个
//!   字节中的置位收拢成一个字节；8 个平面各维护一个 64 位批处理位向量，
//!   每 8 个字（64 字节）做一次 `count_ones` 冲刷，popcount 次数相比
//!   逐字节扫描大幅下降。
//! - 仅靠 `&mut self` 改变状态，类型自动满足 `Send + Sync`，并发下无数据竞争。

pub mod stream;

/// 位平面数量（一个字节 8 位）。
pub const PLANES: usize = 8;

/// 单个 SWAR 字包含的字节数。
const WORD_BYTES: usize = 8;

/// 一批处理的字数：每批 8 个字 = 64 个输入字节，恰好填满每个平面
/// u64 位向量的 64 个位（位 `8w+p` 对应批内第 w 字的第 p 个字节）。
const BATCH_WORDS: usize = 8;

/// 8×8 位矩阵转置。
///
/// 输入字按小端存放 8 个字节，字节 p 占据位段 `8p..8p+8`；转置后输出字
/// 的字节 k（位段 `8k..8k+8`）的第 p 位等于原字节 p 的第 k 位，即输出
/// 字节 k 收拢了位平面 k 在这 8 个输入字节上的全部置位。
///
/// 三级交换（块大小 1/2/4，跨字节移位 7/14/28）的常量经百万随机词
/// 穷举比对验证。
#[inline(always)]
fn transpose8(word: u64) -> u64 {
    let mut x = word;
    let t = (x ^ (x >> 7)) & 0x00AA_00AA_00AA_00AA;
    x = x ^ t ^ (t << 7);
    let t = (x ^ (x >> 14)) & 0x0000_CCCC_0000_CCCC;
    x = x ^ t ^ (t << 14);
    let t = (x ^ (x >> 28)) & 0x0000_0000_F0F0_F0F0;
    x = x ^ t ^ (t << 28);
    x
}

/// 对一批位向量做 popcount 冲刷：`bits[k]` 的置位总数即本批平面 k 的贡献。
#[inline(always)]
fn flush_bits(bits: [u64; PLANES], acc: &mut [u64; PLANES]) {
    for k in 0..PLANES {
        acc[k] += bits[k].count_ones() as u64;
    }
}

/// 纯函数：计算一帧内 8 个位平面各自的置位数。`push` 与测试参照都走它。
///
/// 热路径按 8 字节字推进：每字做一次 8×8 位转置，平面 k 在该字 8 个
/// 字节上的置位被收拢成转置字的字节 k（一个 8 位向量，位 p 对应字节
/// p）。把该字节左移 `8w` 后 OR 进平面 k 的批处理位向量，则位 `8w+p`
/// 正好对应批内第 w 字第 p 字节在平面 k 上的置位。每 8 个字（64 字节）
/// 对 8 个平面各做一次 `count_ones`。
#[inline]
pub fn count_planes(frame: &[u8]) -> [u64; PLANES] {
    let mut acc = [0u64; PLANES];
    let mut bits = [0u64; PLANES];
    let mut in_batch = 0usize;

    let full_words = frame.len() / WORD_BYTES;
    for w in 0..full_words {
        let base = w * WORD_BYTES;
        // try_into 退化为定长拷贝；from_le_bytes 保证大小端机器结果一致。
        let word = u64::from_le_bytes(frame[base..base + WORD_BYTES].try_into().unwrap());
        let t = transpose8(word);
        let shift = in_batch * WORD_BYTES; // 本字在批内的位偏移：0,8,...,56
        for (plane, slot) in bits.iter_mut().enumerate() {
            *slot |= ((t >> (8 * plane)) & 0xFF) << shift;
        }
        in_batch += 1;
        if in_batch == BATCH_WORDS {
            flush_bits(bits, &mut acc);
            bits = [0; PLANES];
            in_batch = 0;
        }
    }
    if in_batch != 0 {
        flush_bits(bits, &mut acc);
    }

    // 尾部不足 8 字节：逐字节朴素处理，至多 7 个字节，不影响热路径。
    for &b in &frame[full_words * WORD_BYTES..] {
        for (plane, slot) in acc.iter_mut().enumerate() {
            *slot += ((b >> plane) & 1) as u64;
        }
    }
    acc
}

/// 位平面置位数累加器。
///
/// 所有状态都是定长整数/数组，不发生堆分配；线程间各自持有实例即可并发，
/// 分段结果可用 [`BitPlaneStats::merge`] 合并。
#[derive(Clone, Debug, Default)]
pub struct BitPlaneStats {
    planes: [u64; PLANES],
    frames: u64,
    rejected: u64,
    bytes: u64,
}

impl BitPlaneStats {
    /// 构造空累加器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 累加一帧。
    ///
    /// 空帧非法：返回 `false`、[`rejected`](Self::rejected) 加一，其余统计
    /// 保持不变。非空帧按位统计后返回 `true`。任何 `&[u8]` 输入都不会越界
    /// 或 panic。
    pub fn push(&mut self, frame: &[u8]) -> bool {
        if frame.is_empty() {
            self.rejected += 1;
            return false;
        }
        let counted = count_planes(frame);
        for (slot, add) in self.planes.iter_mut().zip(counted.iter().copied()) {
            *slot += add;
        }
        self.frames += 1;
        self.bytes += frame.len() as u64;
        true
    }

    /// 供流式解析层登记一帧被线协议拒绝（统计状态的其余部分不变）。
    pub(crate) fn note_rejected(&mut self) {
        self.rejected += 1;
    }

    /// 合并另一个累加器的全部统计（用于多线程分片处理后的归约）。
    pub fn merge(&mut self, other: &Self) {
        for (slot, add) in self.planes.iter_mut().zip(other.planes.iter().copied()) {
            *slot += add;
        }
        self.frames += other.frames;
        self.rejected += other.rejected;
        self.bytes += other.bytes;
    }

    /// 返回 8 个位平面各自的置位数（平面 0 = 字节最低位）。
    pub fn planes(&self) -> [u64; 8] {
        self.planes
    }

    /// 整帧置位总数，恒等于 `planes().iter().sum::<u64>()`。
    pub fn total_ones(&self) -> u64 {
        self.planes.iter().sum()
    }

    /// 返回已接纳帧数。
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// 返回被拒绝的帧数。
    pub fn rejected(&self) -> u64 {
        self.rejected
    }

    /// 返回已接纳的字节数。
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// 清空全部统计。
    pub fn reset(&mut self) {
        self.planes = [0; PLANES];
        self.frames = 0;
        self.rejected = 0;
        self.bytes = 0;
    }

    /// 返回某个位平面的置位密度：该平面置位数 / 已接纳字节数。
    /// 平面下标越界或尚无接纳字节时返回 `0.0`。
    pub fn density(&self, plane: usize) -> f64 {
        if plane >= PLANES || self.bytes == 0 {
            return 0.0;
        }
        self.planes[plane] as f64 / self.bytes as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(frame: &[u8]) -> [u64; 8] {
        let mut counts = [0u64; 8];
        for &b in frame {
            for j in 0..8 {
                counts[j] += ((b >> j) & 1) as u64;
            }
        }
        counts
    }

    #[test]
    fn transpose_matches_bitwise_reference() {
        // 输出字节 k 的第 p 位必须等于输入字节 p 的第 k 位（百万随机词 + 边界）。
        fn reference(w: u64) -> u64 {
            let mut out = 0u64;
            for k in 0..8u32 {
                let mut byte = 0u8;
                for p in 0..8u32 {
                    let in_byte = ((w >> (8 * p)) & 0xFF) as u8;
                    byte |= (((in_byte >> k) & 1) as u8) << p;
                }
                out |= (byte as u64) << (8 * k);
            }
            out
        }
        let mut rng: u64 = 0x1234_5678_9ABC_DEF0;
        for _ in 0..1_000_000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            assert_eq!(transpose8(rng), reference(rng));
        }
        for w in [0u64, u64::MAX, 0x0102_0408_1020_4080, 0x8040_2010_0804_0201] {
            assert_eq!(transpose8(w), reference(w));
        }
    }

    #[test]
    fn all_byte_values_single_byte() {
        // 单字节帧穷举 256 种取值。
        let mut st = BitPlaneStats::new();
        for b in 0u16..=255 {
            let frame = [b as u8];
            assert!(st.push(&frame));
        }
        let mut want = [0u64; 8];
        for b in 0u16..=255 {
            for (j, w) in want.iter_mut().enumerate() {
                *w += ((b >> j) & 1) as u64;
            }
        }
        assert_eq!(st.planes(), want);
        assert_eq!(st.frames(), 256);
        assert_eq!(st.bytes(), 256);
    }

    #[test]
    fn every_length_matches_naive_and_invariant() {
        // 覆盖空帧之后长度 0..300（含全部模 8 余数）与一个超长帧。
        let mut st = BitPlaneStats::new();
        assert!(!st.push(&[]));
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut total_want = [0u64; 8];
        for len in 1..300usize {
            let mut frame = Vec::with_capacity(len);
            for _ in 0..len {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                frame.push((x & 0xFF) as u8);
            }
            assert_eq!(count_planes(&frame), naive(&frame), "len={}", len);
            assert!(st.push(&frame));
            for (w, add) in total_want.iter_mut().zip(naive(&frame).iter().copied()) {
                *w += add;
            }
        }
        assert_eq!(st.planes(), total_want);
        assert_eq!(st.total_ones(), st.planes().iter().sum::<u64>());
        assert_eq!(st.rejected(), 1);
        assert_eq!(st.frames(), 299);

        let big: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        assert!(st.push(&big));
        assert_eq!(count_planes(&big), naive(&big));
    }

    #[test]
    fn reset_and_merge_roundtrip() {
        let mut a = BitPlaneStats::new();
        let mut b = BitPlaneStats::new();
        assert!(a.push(&[0xFF, 0x00, 0xAA]));
        assert!(b.push(&[0x01, 0x02]));
        assert!(!b.push(&[]));
        let snapshot = a.planes();
        a.merge(&b);
        let mut combined = BitPlaneStats::new();
        assert!(combined.push(&[0xFF, 0x00, 0xAA, 0x01, 0x02]));
        assert_eq!(a.planes(), combined.planes());
        // a 接纳 1 帧 + b 接纳 1 帧；拒绝不计入 frames。
        assert_eq!(a.frames(), 2);
        assert_eq!(a.rejected(), 1);
        assert_eq!(a.bytes(), 5);
        a.reset();
        assert_eq!(a.planes(), [0; 8]);
        assert_eq!(a.frames(), 0);
        assert_eq!(a.bytes(), 0);
        // reset 后仍可继续工作。
        assert!(a.push(&[0xFF, 0x00, 0xAA]));
        assert_eq!(a.planes(), snapshot);
    }

    #[test]
    fn density_contract() {
        let mut st = BitPlaneStats::new();
        assert_eq!(st.density(0), 0.0);
        assert!(st.push(&[0xFF, 0x00]));
        assert_eq!(st.density(0), 0.5);
        assert_eq!(st.density(7), 0.5);
        assert_eq!(st.density(8), 0.0);
        assert_eq!(st.density(usize::MAX), 0.0);
    }

    #[test]
    fn send_and_sync() {
        fn assert_bounds<T: Send + Sync>() {}
        assert_bounds::<BitPlaneStats>();
        assert_bounds::<super::stream::FrameStreamer<2112>>();
    }

    #[test]
    fn eight_threads_match_single_thread() {
        // 8 个线程各自处理不相交的帧分片，归约结果必须与单线程逐条一致。
        let frames: Vec<Vec<u8>> = (0..64u32)
            .map(|i| {
                let mut x = 0x9E37_79B9u64.wrapping_add(i as u64 * 0x100);
                (0..(1 + (i as usize) * 37 % 500))
                    .map(|_| {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        (x & 0xFF) as u8
                    })
                    .collect()
            })
            .collect();

        // 单线程参照。
        let mut sequential = BitPlaneStats::new();
        for f in &frames {
            assert!(sequential.push(f));
        }

        // 八线程分片，每线程持有独立累加器（无共享可变状态 → 无数据竞争）。
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let shard: Vec<Vec<u8>> = frames.iter().skip(t).step_by(8).cloned().collect();
                std::thread::spawn(move || {
                    let mut st = BitPlaneStats::new();
                    for f in &shard {
                        assert!(st.push(f));
                    }
                    // 线程内混入空帧拒绝，验证 rejected 也能正确归约。
                    assert!(!st.push(&[]));
                    st
                })
            })
            .collect();
        let mut merged = BitPlaneStats::new();
        for h in handles {
            merged.merge(&h.join().unwrap());
        }
        assert_eq!(merged.planes(), sequential.planes());
        assert_eq!(merged.total_ones(), sequential.total_ones());
        assert_eq!(merged.frames(), sequential.frames());
        assert_eq!(merged.bytes(), sequential.bytes());
        assert_eq!(merged.rejected(), 8, "每个线程各拒绝一个空帧");
    }
}
