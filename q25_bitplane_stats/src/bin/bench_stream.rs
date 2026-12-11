//! 两档内存/吞吐指标的基准。
//!
//! - 4 KB 档：`FrameStreamer4K`（结构体 ≤ 4 KiB），核心计数热路径目标 ≥ 1 GB/s。
//! - 16 KB 档：`FrameStreamer16K`（结构体 ≤ 16 KiB），核心计数热路径目标 > 3 GB/s。
//!
//! 两个档位都全程零堆分配（全局计数分配器验证）。这里打印指标并做正确性
//! 断言；吞吐数字受宿主机调度影响，不写死硬性 panic 阈值。
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use q25_bitplane_stats::stream::{FrameStreamer, FrameStreamer16K, FrameStreamer4K, MAGIC};
use q25_bitplane_stats::BitPlaneStats;

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

struct Wire {
    stream: Vec<u8>,
    /// 朴素逐位参照：整条流全部载荷的 8 个位平面置位数（独立于被测代码）。
    reference: [u64; 8],
}

/// 用 xorshift 字节构造一条只含合法帧的流（flags=1，载荷长度 4 对齐）。
fn build_stream(payload_len: usize, total: usize) -> Wire {
    debug_assert!(payload_len % 4 == 0);
    let mut x: u64 = 0x243F_6A88_85A3_08D3;
    let frame_len = payload_len + 5;
    let n = total / frame_len;
    let mut stream = Vec::with_capacity(n * frame_len);
    let mut reference = [0u64; 8];
    let flags = 0x01u8;
    let hi = (payload_len >> 8) as u8;
    let lo = (payload_len & 0xFF) as u8;
    for _ in 0..n {
        stream.push(MAGIC);
        stream.push(flags);
        stream.push(hi);
        stream.push(lo);
        let mut chk = (MAGIC as usize + flags as usize + hi as usize + lo as usize) & 0xFF;
        for _ in 0..payload_len {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let b = (x & 0xFF) as u8;
            stream.push(b);
            chk = chk.wrapping_add(b as usize);
            // 朴素逐位参照，独立于被测的 SWAR 实现。
            for j in 0..8usize {
                reference[j] += ((b >> j) & 1) as u64;
            }
        }
        stream.push((chk & 0xFF) as u8);
    }
    Wire { stream, reference }
}

fn core_throughput(frame: &[u8], rounds: usize) -> (f64, [u64; 8]) {
    let before = ALLOCS.load(Ordering::Relaxed);
    let mut stats = BitPlaneStats::new();
    let start = Instant::now();
    for _ in 0..rounds {
        stats.push(black_box(frame));
    }
    let elapsed = start.elapsed();
    let allocs = ALLOCS.load(Ordering::Relaxed) - before;
    assert_eq!(allocs, 0, "核心路径出现 {} 次堆分配", allocs);
    let gbps = (frame.len() * rounds) as f64 / elapsed.as_secs_f64() / 1e9;
    (gbps, stats.planes())
}

fn stream_throughput<const CAP: usize>(
    wire: &Wire,
    step: usize,
    rounds: usize,
) -> (f64, [u64; 8], u64) {
    let before = ALLOCS.load(Ordering::Relaxed);
    let mut streamer = FrameStreamer::<CAP>::new();
    let start = Instant::now();
    for _ in 0..rounds {
        let mut pos = 0;
        while pos < wire.stream.len() {
            let take = step.min(wire.stream.len() - pos);
            streamer.feed(black_box(&wire.stream[pos..pos + take]), |_| {});
            pos += take;
        }
        assert_eq!(streamer.finish(), None, "干净流不应残留半帧");
    }
    let elapsed = start.elapsed();
    let allocs = ALLOCS.load(Ordering::Relaxed) - before;
    assert_eq!(allocs, 0, "流式路径出现 {} 次堆分配", allocs);
    let gbps = (wire.stream.len() * rounds) as f64 / elapsed.as_secs_f64() / 1e9;
    (gbps, streamer.planes(), streamer.frames())
}

fn main() {
    const FRAME: usize = 1 << 20;
    const CORE_ROUNDS: usize = 64;

    // 1) 核心计数热路径（两档共用同一份核心代码）。
    let mut frame = std::vec![0u8; FRAME];
    let mut x: u64 = 0x243F_6A88_85A3_08D3;
    for b in frame.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xFF) as u8;
    }
    let (core_gbps, planes) = core_throughput(&frame, CORE_ROUNDS);
    let mut want = [0u64; 8];
    for &b in frame.iter() {
        for j in 0..8 {
            want[j] += ((b >> j) & 1) as u64;
        }
    }
    for w in want.iter_mut() {
        *w *= CORE_ROUNDS as u64;
    }
    assert_eq!(planes, want);

    // 2) 4 KB 档：256 字节载荷帧（远小于 CAP_4K）。
    let wire4k = build_stream(256, 8 << 20);
    // 3) 16 KB 档：8192 字节载荷帧（小于 CAP_16K，但 4K 档无法承载）。
    let wire16k = build_stream(8192, 32 << 20);
    assert!(256 <= q25_bitplane_stats::stream::CAP_4K);
    assert!(8192 > q25_bitplane_stats::stream::CAP_4K);
    assert!(8192 <= q25_bitplane_stats::stream::CAP_16K);

    let (g4k, p4k, f4k) =
        stream_throughput::<{ q25_bitplane_stats::stream::CAP_4K }>(&wire4k, 4096, 8);
    let (g16k, p16k, f16k) =
        stream_throughput::<{ q25_bitplane_stats::stream::CAP_16K }>(&wire16k, 4096, 4);

    // 与朴素逐位参照逐项一致（参照在构造流时独立累加，rounds 倍乘）。
    for j in 0..8 {
        assert_eq!(p4k[j], wire4k.reference[j] * 8, "4K 平面 {} 计数不符", j);
        assert_eq!(p16k[j], wire16k.reference[j] * 4, "16K 平面 {} 计数不符", j);
    }

    // 4) 任意切分不影响结果：1 字节切块，最极端场景（单轮，与单轮参照比对）。
    let (g1, p1, f1) =
        stream_throughput::<{ q25_bitplane_stats::stream::CAP_16K }>(&wire16k, 1, 1);
    assert_eq!(p1, wire16k.reference);
    // f16k 是 4 轮的累计帧数，f1 是单轮，二者按轮次对齐后应相等。
    assert_eq!(f1 * 4, f16k);

    println!("core push:        {:7.2} GB/s (1 MiB 帧 × {})", core_gbps, CORE_ROUNDS);
    println!(
        "stream 4K tier:   {:7.2} GB/s, struct={} B (<=4096), frames={}",
        g4k,
        core::mem::size_of::<FrameStreamer4K>(),
        f4k
    );
    println!(
        "stream 16K tier:  {:7.2} GB/s, struct={} B (<=16384), frames={}",
        g16k,
        core::mem::size_of::<FrameStreamer16K>(),
        f16k
    );
    println!("1-byte chunks:    {:7.2} GB/s, 结果与 4096 切块一致", g1);
    println!("planes(16K)={:?}", p16k);
}
