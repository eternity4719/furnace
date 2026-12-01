//! 硬件配置检测。
//!
//! 每一项独立采集,任何一项失败只把那一项记为"未知"(字段为 `None` / 列表为空),
//! 错误写进 [`HardwareInfo::errors`],不影响其他项。序列号类信息一律不采集。

mod model;
pub mod parse;
pub mod sensors;
mod text;
#[cfg(windows)]
mod win;

pub use model::*;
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
