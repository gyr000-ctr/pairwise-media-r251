//! 位平面统计组件（桩）。
//!
//! 灰度帧按字节从左到右送入，字节内第 0 位是低位。组件分别统计 8 个位平面上
//! 为 1 的位数，跨帧累加。空帧非法：push 返回 false、计入 rejected、不改动统计。

#[derive(Clone, Debug)]
pub struct BitPlaneStats {
    _priv: (),
}

impl Default for BitPlaneStats {
    fn default() -> Self {
        Self::new()
    }
}

impl BitPlaneStats {
    pub fn new() -> Self {
        todo!("构造累加器")
    }

    pub fn push(&mut self, frame: &[u8]) -> bool {
        todo!("累加一帧，空帧返回 false")
    }

    pub fn planes(&self) -> [u64; 8] {
        todo!("返回 8 个位平面各自的置位数")
    }

    pub fn frames(&self) -> u64 {
        todo!("返回已接纳帧数")
    }

    pub fn rejected(&self) -> u64 {
        todo!("返回被拒绝的帧数")
    }

    pub fn bytes(&self) -> u64 {
        todo!("返回已接纳的字节数")
    }

    pub fn reset(&mut self) {
        todo!("清空全部统计")
    }

    pub fn density(&self, plane: usize) -> f64 {
        todo!("返回某个位平面的置位密度，越界或空帧时为 0.0")
    }
}
