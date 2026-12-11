# q25_bitplane_stats

## 现象与目标

位平面统计：灰度帧要按位给出 8 个位平面各自的置位数，现有实现逐字节逐位判断，帧一大就拖垮整条链路，每帧都在反复申请堆内存，跨帧累计的代价随帧数放大。请交付可被 Rust 宿主直接链接的组件：单帧百万像素级图像下吞吐不低于 1 GB/s，处理期间堆分配次数为零；各平面计数与只读参照逐项一致，任一不一致即不合格。非法输入必须被拒绝且不影响后续。不引入第三方 crate。

## 怎么跑

```bash
cd q25_bitplane_stats && cargo test --release --offline -q
cd q25_bitplane_stats && cargo run --release --offline --bin bench
```

- 所属领域：AI Infra 与底层算法
- 子方向：C/C++/Rust 极限性能优化
- 任务类型：功能开发
- 环境可复现等级：无外部依赖（离线）
