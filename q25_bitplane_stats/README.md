# q25_bitplane_stats

## 现象与目标

位平面统计：灰度帧要按位给出 8 个位平面各自的置位数，帧一大整条链路的耗时随帧数放大，峰值内存也一路抬升。请交付可被 Rust 宿主直接链接的组件：处理加速不低于只读参照的 25 倍，峰值额外内存不超过参照的八分之一，两条须同时成立；任意切分与任意帧序下 8 个平面的置位数逐位相同，且与只读参照逐项一致，任一不一致即不合格。非法输入必须被拒绝且不影响后续。不引入第三方 crate。

## 怎么跑

```bash
cd q25_bitplane_stats && cargo test --release --offline -q
cd q25_bitplane_stats && cargo run --release --offline --bin bench
```

- 所属领域：AI Infra 与底层算法
- 子方向：C/C++/Rust 极限性能优化
- 任务类型：功能开发
- 环境可复现等级：无外部依赖（离线）
