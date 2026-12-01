//! 不用驱动、不用管理员能读的传感器:显卡温度、硬盘温度、处理器实际频率。
//!
//! 处理器温度不读:Windows 没有公开接口,要装内核驱动读处理器寄存器(会报毒、要管理员),
//! 和"双击就用"冲突。跑分时看处理器实际频率掉没掉,一样能发现过热降频。

use serde::{Deserialize, Serialize};

/// 一块显卡的核心温度
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GpuTemp {
    pub name: String,
    pub celsius: f32,
}

/// 所有真显卡的温度(读不到温度的不列;核显多半读不到)
pub fn gpu_temperatures() -> Vec<GpuTemp> {
    #[cfg(windows)]
    {
        crate::win::sensors::gpu_temperatures()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 硬盘温度
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct DiskTemp {
    pub celsius: f32,
    /// 硬盘自己报的警告温度(到了就会降速);很多盘不报
    pub warning_c: Option<f32>,
}

/// 第 `number` 块物理硬盘的温度
pub fn disk_temperature(number: u32) -> Option<DiskTemp> {
    #[cfg(windows)]
    {
        crate::win::sensors::disk_temperature(number)
    }
    #[cfg(not(windows))]
    {
        let _ = number;
        None
    }
}

/// 盘符(如 `C`)所在的物理硬盘编号
pub fn disk_number_of(letter: char) -> Option<u32> {
    #[cfg(windows)]
    {
        crate::win::sensors::disk_number_of(letter)
    }
    #[cfg(not(windows))]
    {
        let _ = letter;
        None
    }
}

#[cfg(windows)]
pub use crate::win::sensors::CpuClock;

/// 非 Windows 没有这个计数器
#[cfg(not(windows))]
pub struct CpuClock;

#[cfg(not(windows))]
impl CpuClock {
    pub fn open() -> Option<Self> {
        None
    }
    pub fn percent(&mut self) -> Option<f64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 在本机读一遍看看(cargo test -p hwinfo 本机读数 -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn 本机读数() {
        println!("显卡:{:?}", gpu_temperatures());
        for n in 0..4 {
            println!("硬盘 {n}:{:?}", disk_temperature(n));
        }
        println!("C 盘在硬盘 {:?}", disk_number_of('C'));
        let mut clock = CpuClock::open().expect("打不开性能计数器");
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            println!("处理器频率 {:?}%", clock.percent());
        }
    }
}
