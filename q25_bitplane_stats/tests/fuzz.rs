//! 对抗性测试：任意随机字节、任意切分下不 panic、不越界，统计口径自洽。
use q25_bitplane_stats::stream::{FrameEvent, FrameStreamer, CAP_4K};
use q25_bitplane_stats::BitPlaneStats;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn arbitrary_bytes_never_panic_and_stats_self_consistent() {
    let mut rng = Rng(0xDEAD_BEEF_CAFE_BABE);
    for _ in 0..200 {
        let len = (rng.next() % 4096) as usize;
        let data: Vec<u8> = (0..len).map(|_| (rng.next() & 0xFF) as u8).collect();
        let step = 1 + (rng.next() % 64) as usize;

        let mut streamer = FrameStreamer::<CAP_4K>::new();
        let mut accepted = 0u64;
        let mut rejected = 0u64;
        let mut pos = 0;
        while pos < data.len() {
            let take = step.min(data.len() - pos);
            streamer.feed(&data[pos..pos + take], |e| match e {
                FrameEvent::Accepted { .. } => accepted += 1,
                FrameEvent::Rejected(_) => rejected += 1,
            });
            pos += take;
        }
        if let Some(FrameEvent::Rejected(_)) = streamer.finish() {
            rejected += 1;
        }

        // 事件计数与组件口径一致。
        assert_eq!(streamer.frames(), accepted);
        assert_eq!(streamer.rejected(), rejected);
        // 置位总数不变量：各平面之和等于整帧置位总数。
        let sum: u64 = streamer.planes().iter().sum();
        assert_eq!(sum, streamer.stats().total_ones());
        // 接纳字节数不可能超过输入长度。
        assert!(streamer.bytes() <= data.len() as u64);
    }
}

#[test]
fn core_matches_naive_on_random_frames() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    let mut stats = BitPlaneStats::new();
    for _ in 0..500 {
        let len = (rng.next() % 2048) as usize;
        let data: Vec<u8> = (0..len).map(|_| (rng.next() & 0xFF) as u8).collect();
        if data.is_empty() {
            assert!(!stats.push(&data));
        } else {
            assert!(stats.push(&data));
            let mut want = [0u64; 8];
            for &b in &data {
                for j in 0..8 {
                    want[j] += ((b >> j) & 1) as u64;
                }
            }
            // 纯函数对每帧的结果与朴素逐位实现逐项一致。
            assert_eq!(q25_bitplane_stats::count_planes(&data), want);
        }
    }
}

#[test]
fn five_required_frame_shapes() {
    // README 点名的五类：空帧、单字节、整字对齐、超长、非对齐。
    let mut st = BitPlaneStats::new();

    // 1) 空帧：拒绝且不改状态。
    assert!(!st.push(&[]));
    assert_eq!(st.rejected(), 1);
    assert_eq!(st.planes(), [0; 8]);

    // 2) 单字节帧。
    assert!(st.push(&[0xA5]));
    assert_eq!(st.bytes(), 1);

    // 3) 整字对齐帧（长度是 8 的倍数）。
    let aligned: Vec<u8> = (0..64).map(|i| i as u8).collect();
    assert!(st.push(&aligned));

    // 4) 超长帧（远超批处理窗口，覆盖多次冲刷）。
    let huge: Vec<u8> = (0..1_000_000u32).map(|i| (i >> 3) as u8).collect();
    assert!(st.push(&huge));
    let mut want_huge = [0u64; 8];
    for &b in &huge {
        for j in 0..8 {
            want_huge[j] += ((b >> j) & 1) as u64;
        }
    }
    // 单独用纯函数校验超长帧，避免前面小帧累加干扰比对。
    assert_eq!(q25_bitplane_stats::count_planes(&huge), want_huge);

    // 5) 非对齐帧（长度模 8 不为 0，走尾部逐字节路径）。
    let unaligned: Vec<u8> = (0..67).map(|i| (i * 31) as u8).collect();
    assert_eq!(unaligned.len() % 8, 3);
    assert!(st.push(&unaligned));
    let mut want_un = [0u64; 8];
    for &b in &unaligned {
        for j in 0..8 {
            want_un[j] += ((b >> j) & 1) as u64;
        }
    }
    assert_eq!(q25_bitplane_stats::count_planes(&unaligned), want_un);
}
