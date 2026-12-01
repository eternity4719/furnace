//! 硬件配置检测。
//!
//! 每一项独立采集,任何一项失败只把那一项记为"未知"(字段为 `None` / 列表为空),
//! 错误写进 [`HardwareInfo::errors`],不影响其他项。序列号不在 [`collect`] 里,
//! 单独由 [`collect_serials`] 按需读取,只在本机显示(见 [`Serials`])。

mod model;
pub mod parse;
pub mod sensors;
mod text;
#[cfg(windows)]
mod win;

pub use model::*;
use std::path::Path;
pub use text::to_text;

/// 当前本地时间 `YYYY-MM-DD HH:MM:SS`(非 Windows 返回空串)。
pub fn now_text() -> String {
    #[cfg(windows)]
    {
        win::local_time_text()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

/// 采集本机全部硬件信息。各项并行采集,目标总耗时 < 2 秒。
pub fn collect() -> HardwareInfo {
    #[cfg(windows)]
    {
        win::collect()
    }
    #[cfg(not(windows))]
    {
        HardwareInfo {
            errors: vec![CollectError {
                section: "全部".into(),
                message: "当前只支持 Windows".into(),
            }],
            ..Default::default()
        }
    }
}

/// 某个目录所在分区的(剩余, 总共)字节数;读不到返回 None
pub fn disk_space(dir: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        win::util::disk_space(dir)
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        None
    }
}

/// 读序列号(整机、主板、硬盘、内存、显示器)。只给详情页点"显示序列号"时用,
/// 结果不进配置单、分享图、历史记录和导出文件。
pub fn collect_serials() -> Serials {
    #[cfg(windows)]
    {
        win::serial::collect()
    }
    #[cfg(not(windows))]
    {
        Serials::default()
    }
}
