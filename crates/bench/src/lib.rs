//! 跑分。
//!
//! 四大项:CPU、内存、硬盘、显卡。每个子项先预热,再跑 3 轮取中位数;随时可取消,
//! 取消在 1 秒内生效。只给各项实测值,不折算分数、不汇总总分;测试方法见 `docs/benchmarks.md`。

mod affinity;
pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
mod model;
pub mod monitor;
pub mod precheck;
mod runner;

pub use model::*;
pub use runner::{Cancelled, run};

/// 测试方法版本。改了任何一项的测试负载或计时口径就加一,
/// 新旧版本测出来的数不能直接比,界面对比时会提示。
///
/// - 2:显卡渲染改正背面剔除方向(原来剔掉的是朝相机的面);显卡计算着色器四个分量都带线程号;
///   显卡每批的量按速度自适应;硬盘 4K 随机每一轮换一串偏移
pub const BENCH_VERSION: u32 = 2;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// 取消标记。界面点"取消"或命令行按 Ctrl+C 时置位,各项测试在循环里检查。
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    /// 取消了就返回 `Err(Cancelled)`,方便在循环里用 `?`。
    pub fn check(&self) -> Result<(), Cancelled> {
        if self.is_cancelled() {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }
}
