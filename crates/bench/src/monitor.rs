//! 跑分期间的监测:每秒读一次处理器实际频率、显卡温度、测试盘温度,推给界面实时显示;
//! 结束后汇总成 [`SensorReport`] 存进记录,发现降频、过热就给提示。
//!
//! 处理器温度不读(要内核驱动,见 `hwinfo::sensors`)。过热最直接的后果是降频,
//! 所以看多核满载时的实际频率:掉到基础频率以下,多半是过热或供电受限。

use crate::{BenchOptions, Category, Progress, disk};
use hwinfo::sensors::{self, CpuClock};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// 采样间隔
const INTERVAL: Duration = Duration::from_secs(1);
/// 多核满载时实际频率低于基础频率的这个比例,提示降频
const THROTTLE_PERCENT: f64 = 85.0;
/// 显卡核心温度到这个数提示偏热(多数显卡 83~87 °C 开始自己降频)
const GPU_HOT_C: f32 = 85.0;
/// 硬盘没报自己的警告温度时,到这个数提示偏热(固态多在 70~80 °C 开始降速);
/// 报了就用它的(NVMe 的 WCTEMP,常见 80 多度,持续写入时 70 多度是正常的)
const DISK_HOT_C: f32 = 70.0;

/// 一次读数,推给界面
#[derive(Serialize, Clone, Debug, Default)]
pub struct SensorSample {
    /// 处理器实际频率,相对基础频率的百分比(睿频时超过 100)
    pub cpu_percent: Option<f64>,
    /// 处理器实际频率(MHz) = 百分比 × 基础频率;不知道基础频率就没有
    pub cpu_mhz: Option<f64>,
    /// 最热的那块显卡的温度
    pub gpu_c: Option<f32>,
    /// 测试盘的温度
    pub disk_c: Option<f32>,
    /// 多核满载时频率掉到了基础频率的 85% 以下(单核测试、空闲时频率低是正常的,不算)
    pub cpu_low: bool,
    pub gpu_hot: bool,
    pub disk_hot: bool,
}

/// 存进记录的汇总。各值只统计对应那一项跑的时候;那一项没跑或读不到就是 None
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SensorReport {
    pub base_mhz: Option<u32>,
    /// 处理器多核测试期间实际频率的平均值和最低值(相对基础频率的百分比)
    pub cpu_avg_percent: Option<f64>,
    pub cpu_min_percent: Option<f64>,
    /// 显卡测试期间显卡的最高温度
    pub gpu_max_c: Option<f32>,
    /// 硬盘测试期间测试盘的最高温度
    pub disk_max_c: Option<f32>,
    /// 发现的问题(降频、过热),没有就是空
    pub alerts: Vec<String>,
}

/// 一次读数 + 读的时候在跑哪一项
struct Tagged {
    category: Option<Category>,
    multi_core: bool,
    sample: SensorSample,
    /// 这次判断硬盘偏热用的线(盘自己报的警告温度,没有就是 [`DISK_HOT_C`])
    disk_limit: f32,
}

/// 当前在跑哪一项,由进度事件更新
#[derive(Clone, Copy, Default)]
struct Phase {
    category: Option<Category>,
    multi_core: bool,
}

pub struct Monitor {
    phase: Arc<Mutex<Phase>>,
    stop: Sender<()>,
    thread: Option<JoinHandle<Vec<Tagged>>>,
    base_mhz: Option<u32>,
}

impl Monitor {
    /// 开始监测。`base_mhz` 是处理器基础频率(来自配置检测),`on_sample` 每秒调用一次
    pub fn start(
        opts: &BenchOptions,
        base_mhz: Option<u32>,
        on_sample: impl Fn(&SensorSample) + Send + 'static,
    ) -> Self {
        let phase = Arc::new(Mutex::new(Phase::default()));
        let (stop, stopped) = mpsc::channel::<()>();
        let disk = test_disk_number(opts);
        let shared = phase.clone();
        let thread = std::thread::spawn(move || {
            // 计数器在采样线程里开:句柄不跨线程
            let mut clock = CpuClock::open();
            let mut samples = Vec::new();
            loop {
                match stopped.recv_timeout(INTERVAL) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => return samples,
                }
                let p = shared.lock().map(|p| *p).unwrap_or_default();
                let cpu_percent = clock.as_mut().and_then(CpuClock::percent);
                let gpu_c = sensors::gpu_temperatures()
                    .into_iter()
                    .map(|g| g.celsius)
                    .reduce(f32::max);
                let disk_t = disk.and_then(sensors::disk_temperature);
                let disk_c = disk_t.map(|t| t.celsius);
                let disk_limit = disk_t.and_then(|t| t.warning_c).unwrap_or(DISK_HOT_C);
                let sample = SensorSample {
                    cpu_percent,
                    cpu_mhz: cpu_percent.zip(base_mhz).map(|(p, b)| p / 100.0 * b as f64),
                    gpu_c,
                    disk_c,
                    cpu_low: p.multi_core && cpu_percent.is_some_and(|v| v < THROTTLE_PERCENT),
                    gpu_hot: gpu_c.is_some_and(|c| c >= GPU_HOT_C),
                    disk_hot: disk_c.is_some_and(|c| c >= disk_limit),
                };
                on_sample(&sample);
                samples.push(Tagged {
                    category: p.category,
                    multi_core: p.multi_core,
                    sample,
                    disk_limit,
                });
            }
        });
        Self {
            phase,
            stop,
            thread: Some(thread),
            base_mhz,
        }
    }

    /// 收到进度时调用,记下现在在跑哪一项
    pub fn track(&self, p: &Progress) {
        if let Ok(mut phase) = self.phase.lock() {
            *phase = Phase {
                category: Some(p.category),
                multi_core: p
                    .subtest
                    .as_deref()
                    .is_some_and(|id| id.ends_with(".multi")),
            };
        }
    }

    /// 停止监测并汇总
    pub fn finish(mut self) -> SensorReport {
        let _ = self.stop.send(());
        let samples = self
            .thread
            .take()
            .and_then(|t| t.join().ok())
            .unwrap_or_default();
        summarize(&samples, self.base_mhz)
    }
}

/// 硬盘测试实际写在哪个盘,就看那块硬盘的温度
fn test_disk_number(opts: &BenchOptions) -> Option<u32> {
    disk::test_drive(opts).and_then(sensors::disk_number_of)
}

fn summarize(samples: &[Tagged], base_mhz: Option<u32>) -> SensorReport {
    let in_cat = |c: Category| samples.iter().filter(move |t| t.category == Some(c));
    // 多核测试期间的频率。每段多核测试的第一个读数含着切换前的空档,不算
    let cpu: Vec<f64> = samples
        .windows(2)
        .filter(|w| w[0].multi_core && w[1].multi_core && w[1].category == Some(Category::Cpu))
        .filter_map(|w| w[1].sample.cpu_percent)
        .collect();
    let cpu_avg_percent = (!cpu.is_empty()).then(|| cpu.iter().sum::<f64>() / cpu.len() as f64);
    let cpu_min_percent = cpu.iter().copied().reduce(f64::min);
    let gpu_max_c = in_cat(Category::Gpu)
        .filter_map(|t| t.sample.gpu_c)
        .reduce(f32::max);
    // 硬盘测试期间最热的那个读数,连同当时用的偏热线
    let disk_hottest = in_cat(Category::Disk)
        .filter_map(|t| t.sample.disk_c.map(|c| (c, t.disk_limit)))
        .reduce(|a, b| if b.0 > a.0 { b } else { a });
    let disk_max_c = disk_hottest.map(|(c, _)| c);

    let mut alerts = Vec::new();
    // 连着两个读数都低才算降频:只低一下多半是后台程序抢了一下,或多核测试每轮之间线程在收尾
    let throttled = cpu
        .windows(2)
        .any(|w| w[0] < THROTTLE_PERCENT && w[1] < THROTTLE_PERCENT);
    if let Some(min) = cpu_min_percent
        && throttled
    {
        let at = base_mhz
            .map(|b| format!("(约 {:.2} GHz)", min / 100.0 * b as f64 / 1000.0))
            .unwrap_or_default();
        alerts.push(format!(
            "处理器满载时实际频率持续低于基础频率,最低只有 {min:.0}%{at},在降频。\
             常见原因是散热不够或供电受限:笔记本插上电源、电源模式改成最佳性能;台式机检查散热器和机箱风道"
        ));
    }
    if let Some(c) = gpu_max_c
        && c >= GPU_HOT_C
    {
        alerts.push(format!(
            "显卡最高 {c:.0} °C,偏热,显卡会自己降频。检查显卡风扇、清灰,机箱风道"
        ));
    }
    if let Some((c, limit)) = disk_hottest
        && c >= limit
    {
        alerts.push(format!(
            "硬盘最高 {c:.0} °C,到了 {limit:.0} °C 的警告线,长时间读写会降速。固态硬盘可以加个散热片"
        ));
    }
    SensorReport {
        base_mhz,
        cpu_avg_percent,
        cpu_min_percent,
        gpu_max_c,
        disk_max_c,
        alerts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(category: Category, multi_core: bool, sample: SensorSample) -> Tagged {
        Tagged {
            category: Some(category),
            multi_core,
            sample,
            disk_limit: DISK_HOT_C,
        }
    }

    fn cpu(p: f64) -> SensorSample {
        SensorSample {
            cpu_percent: Some(p),
            ..Default::default()
        }
    }

    #[test]
    fn 多核频率只算满载期间且跳过每段第一个读数() {
        let samples = vec![
            tag(Category::Cpu, false, cpu(130.0)),
            tag(Category::Cpu, true, cpu(60.0)), // 刚切到多核,不算
            tag(Category::Cpu, true, cpu(110.0)),
            tag(Category::Cpu, true, cpu(100.0)),
            tag(Category::Memory, false, cpu(50.0)),
        ];
        let r = summarize(&samples, Some(4000));
        assert_eq!(r.cpu_min_percent, Some(100.0));
        assert_eq!(r.cpu_avg_percent, Some(105.0));
        assert!(r.alerts.is_empty());
    }

    #[test]
    fn 降频和过热给提示() {
        let hot = |gpu_c, disk_c| SensorSample {
            gpu_c,
            disk_c,
            ..Default::default()
        };
        let samples = vec![
            tag(Category::Cpu, true, cpu(100.0)),
            tag(Category::Cpu, true, cpu(70.0)),
            tag(Category::Cpu, true, cpu(75.0)),
            tag(Category::Disk, false, hot(None, Some(72.0))),
            tag(Category::Gpu, false, hot(Some(88.0), Some(90.0))),
        ];
        let r = summarize(&samples, Some(4000));
        assert_eq!(r.cpu_min_percent, Some(70.0));
        // 硬盘只看硬盘测试期间
        assert_eq!(r.disk_max_c, Some(72.0));
        assert_eq!(r.gpu_max_c, Some(88.0));
        assert_eq!(r.alerts.len(), 3);
        assert!(r.alerts[0].contains("2.80 GHz"), "{}", r.alerts[0]);
    }

    #[test]
    fn 频率只低一下不算降频() {
        let samples = vec![
            tag(Category::Cpu, true, cpu(110.0)),
            tag(Category::Cpu, true, cpu(110.0)),
            tag(Category::Cpu, true, cpu(60.0)),
            tag(Category::Cpu, true, cpu(110.0)),
        ];
        let r = summarize(&samples, Some(4000));
        // 最低值照记,但不提示
        assert_eq!(r.cpu_min_percent, Some(60.0));
        assert!(r.alerts.is_empty());
    }

    #[test]
    fn 硬盘按自己报的警告温度判断() {
        let disk = |c, limit| Tagged {
            disk_limit: limit,
            ..tag(
                Category::Disk,
                false,
                SensorSample {
                    disk_c: Some(c),
                    ..Default::default()
                },
            )
        };
        // 警告线 82 °C 的盘到 75 °C 不提示
        assert!(summarize(&[disk(75.0, 82.0)], None).alerts.is_empty());
        let r = summarize(&[disk(75.0, 82.0), disk(83.0, 82.0)], None);
        assert_eq!(r.disk_max_c, Some(83.0));
        assert!(r.alerts[0].contains("82 °C"), "{}", r.alerts[0]);
    }

    #[test]
    fn 没跑的项是空() {
        let r = summarize(&[], None);
        assert_eq!(r, SensorReport::default());
    }
}
