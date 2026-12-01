//! Windows 采集实现。每一项一个线程并行跑,各自初始化 COM / 打开 WMI 连接,互不影响;
//! 总共最多等 [`TIMEOUT`],没回来的项记"读取超时"。

mod board;
mod cpu;
mod device;
mod devices;
mod disk;
mod display;
mod gpu;
mod memory;
mod nvme;
mod os;
mod power;
pub(crate) mod sensors;
pub(crate) mod serial;
pub(crate) mod util;

use crate::{CollectError, HardwareInfo};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub use util::local_time_text;

type SectionResult<T> = Result<T, String>;

/// 从开始采集算起最多等这么久;某项 WMI 查询卡住时其余项照常出结果
const TIMEOUT: Duration = Duration::from_secs(2);

/// 一项采集线程发回来的结果(线程 panic 也会被接住发回来)
type Sent<T> = std::thread::Result<SectionResult<T>>;

pub fn collect() -> HardwareInfo {
    let start = Instant::now();
    let deadline = start + TIMEOUT;
    let mut info = HardwareInfo {
        collected_at: util::local_time_text(),
        ..Default::default()
    };
    let mut errors: Vec<CollectError> = Vec::new();

    let cpu = spawn(cpu::collect);
    let board = spawn(board::collect);
    let memory = spawn(memory::collect);
    let gpus = spawn(gpu::collect);
    let disks = spawn(disk::collect);
    let displays = spawn(display::collect);
    let os = spawn(os::collect);
    let battery = spawn(power::collect_battery);
    let computer = spawn(devices::collect_computer);
    let network = spawn(devices::collect_network);
    let audio = spawn(devices::collect_audio);

    info.cpu = take("处理器", cpu, deadline, &mut errors);
    info.motherboard = take("主板", board, deadline, &mut errors);
    info.memory = take("内存", memory, deadline, &mut errors);
    info.gpus = take("显卡", gpus, deadline, &mut errors).unwrap_or_default();
    info.disks = take("硬盘", disks, deadline, &mut errors).unwrap_or_default();
    info.displays = take("显示器", displays, deadline, &mut errors).unwrap_or_default();
    info.os = take("系统", os, deadline, &mut errors);
    // 电池:Ok(None) 是台式机没电池,不算错误
    info.battery = take("电池", battery, deadline, &mut errors).flatten();
    // 组装机没有整机型号,Ok(None) 不算错误
    info.computer = take("整机", computer, deadline, &mut errors).flatten();
    info.network = take("网卡", network, deadline, &mut errors).unwrap_or_default();
    info.audio = take("声卡", audio, deadline, &mut errors).unwrap_or_default();

    info.errors = errors;
    info.elapsed_ms = start.elapsed().as_millis() as u64;
    info
}

/// 起一个独立线程跑一项采集。超时的线程不等也不杀,放着自己跑完(各自持有 COM,不共享状态)。
fn spawn<T: Send + 'static>(f: fn() -> SectionResult<T>) -> Receiver<Sent<T>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // 接收方超时走了的话发送会失败,不用管
        let _ = tx.send(std::panic::catch_unwind(f));
    });
    rx
}

/// 收一项的结果:采集函数返回错误、线程 panic、超时都只记错误,这一项当作未知。
fn take<T>(
    section: &str,
    rx: Receiver<Sent<T>>,
    deadline: Instant,
    errors: &mut Vec<CollectError>,
) -> Option<T> {
    let message = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Ok(Ok(v))) => return Some(v),
        Ok(Ok(Err(e))) => e,
        Ok(Err(panic)) => panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "采集线程崩溃".into()),
        Err(RecvTimeoutError::Timeout) => "读取超时".into(),
        Err(RecvTimeoutError::Disconnected) => "采集线程崩溃".into(),
    };
    errors.push(CollectError {
        section: section.into(),
        message,
    });
    None
}
