//! 性质测试：与金标逐项一致、与朴素实现一致、按字节计的置位总数不变量、非法帧被拒。
use q25_bitplane_stats::BitPlaneStats;

fn frame_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push((x & 0xFF) as u8);
    }
    out
}

fn naive(frame: &[u8]) -> [u64; 8] {
    let mut counts = [0u64; 8];
    for &b in frame.iter() {
        for j in 0..8 {
            counts[j] += ((b >> j) & 1) as u64;
        }
    }
    counts
}

#[test]
fn golden_rows_match() {
    let text = include_str!("gold_hex.txt");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let seed: u64 = it.next().unwrap().parse().unwrap();
        let len: usize = it.next().unwrap().parse().unwrap();
        let want: Vec<u64> = it.map(|h| u64::from_str_radix(h, 16).unwrap()).collect();
        let data = frame_bytes(seed, len);
        let mut st = BitPlaneStats::new();
        assert!(st.push(&data));
        assert_eq!(st.planes().to_vec(), want, "seed={} len={}", seed, len);
        rows += 1;
    }
    assert!(rows >= 6, "金标行数不足：{}", rows);
}

#[test]
fn matches_naive_and_total_bit_invariant() {
    for len in 1..=70usize {
        let data = frame_bytes(0x1234_5678_9ABC_DEF0 ^ len as u64, len);
        let mut st = BitPlaneStats::new();
        assert!(st.push(&data));
        assert_eq!(st.planes(), naive(&data), "len={}", len);
        let sum: u64 = st.planes().iter().sum();
        let want_bits: u64 = data.iter().map(|b| b.count_ones() as u64).sum();
        assert_eq!(sum, want_bits, "len={} 各平面置位总数不等于整帧置位数", len);
    }
    let big = frame_bytes(99, 100_000);
    let mut st = BitPlaneStats::new();
    assert!(st.push(&big));
    assert_eq!(st.planes(), naive(&big));
}

#[test]
fn accumulates_across_frames_and_resets() {
    let a = frame_bytes(11, 1000);
    let b = frame_bytes(22, 7);
    let mut st = BitPlaneStats::new();
    assert!(st.push(&a));
    assert!(st.push(&b));
    let na = naive(&a);
    let nb = naive(&b);
    let want: Vec<u64> = (0..8).map(|j| na[j] + nb[j]).collect();
    assert_eq!(st.planes().to_vec(), want);
    assert_eq!(st.frames(), 2);
    assert_eq!(st.bytes(), 1007);
    let d = st.density(3);
    assert!(d > 0.0 && d < 1.0, "密度 {} 越界", d);
    assert_eq!(st.density(8), 0.0);
    st.reset();
    assert_eq!(st.frames(), 0);
    assert_eq!(st.planes(), [0u64; 8]);
    assert!(st.push(&a));
    assert_eq!(st.planes(), na);
}

#[test]
fn empty_frame_is_rejected_without_touching_state() {
    let mut st = BitPlaneStats::new();
    assert!(!st.push(&[]));
    assert_eq!(st.rejected(), 1);
    assert_eq!(st.frames(), 0);
    assert_eq!(st.bytes(), 0);
    assert_eq!(st.planes(), [0u64; 8]);
    assert!(st.push(&[0xFF, 0x00]));
    assert_eq!(st.frames(), 1);
    assert_eq!(st.planes(), naive(&[0xFF, 0x00]));
}
