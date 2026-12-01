//! 跑分调度:按大项顺序跑,统一计时口径,推进度。

use crate::{
    BenchOptions, CancelToken, Category, CategoryResult, Progress, SubResult, Timing, cpu, disk,
    gpu, memory,
};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// 被用户取消
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("已取消")
    }
}

/// 一个子项没测完的原因:被取消整次跑分作废;出错只把这一大项跳过,已测完的子项照留
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abort {
    Cancelled,
    /// 出错了,内容是写进结果的跳过原因
    Failed(String),
}

impl From<Cancelled> for Abort {
    fn from(_: Cancelled) -> Self {
        Abort::Cancelled
    }
}

impl Abort {
    pub fn failed(reason: impl Into<String>) -> Self {
        Abort::Failed(reason.into())
    }
}

/// 一个子项的定义:标识、名称、单位、方向
#[derive(Clone, Copy, Debug)]
pub struct SubSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub lower_is_better: bool,
}

/// 进度上报器:知道一共有多少个子项、现在做到第几个,换算整体进度
pub struct Reporter<'a> {
    category: Category,
    total_subs: usize,
    done_subs: usize,
    /// 上一次报出去的整体进度;进度条只进不退
    last: f64,
    /// 正在测的子项,随进度报出去
    current: Option<&'static str>,
    callback: &'a mut dyn FnMut(Progress),
}

impl<'a> Reporter<'a> {
    /// 单元测试用:进度丢给指定的回调
    #[cfg(test)]
    pub fn for_test(callback: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            category: Category::Disk,
            total_subs: 1,
            done_subs: 0,
            last: 0.0,
            current: None,
            callback,
        }
    }

    /// 子项内部的阶段进度,`part` 是这个子项完成了多少(0~1)
    pub fn stage(&mut self, stage: impl Into<String>, part: f64) {
        let fraction = (self.done_subs as f64 + part.clamp(0.0, 1.0)) / self.total_subs as f64;
        self.report(stage.into(), fraction, None);
    }

    fn finish(&mut self, sub: &SubResult) {
        self.done_subs += 1;
        let fraction = self.done_subs as f64 / self.total_subs as f64;
        self.report(format!("{} 完成", sub.name), fraction, Some(sub.clone()));
        self.current = None;
    }

    fn report(&mut self, stage: String, fraction: f64, finished: Option<SubResult>) {
        self.last = fraction.min(1.0).max(self.last);
        (self.callback)(Progress {
            category: self.category,
            stage,
            subtest: self.current.map(String::from),
            fraction: self.last,
            finished,
        });
    }
}

/// 按"预热一次 + 跑 N 轮取中位数"测一个子项。
///
/// `run_for(时长)` 跑大约这么久的负载,返回这段时间的速率(越大越好的量,
/// 延迟类也由调用方自己返回原始值)。被取消返回 `Abort::Cancelled`,出错返回 `Abort::Failed`。
/// 每跑完一段都查一次取消:被取消的那一段是半截的,不能当结果。
pub fn measure(
    spec: SubSpec,
    timing: Timing,
    cancel: &CancelToken,
    rep: &mut Reporter<'_>,
    mut run_for: impl FnMut(Duration) -> Result<f64, Abort>,
) -> Result<SubResult, Abort> {
    let phases = (timing.rounds + 1) as f64;
    cancel.check()?;
    rep.current = Some(spec.id);
    rep.stage(format!("{} · 预热", spec.name), 0.0);
    run_for(timing.warmup)?;
    cancel.check()?;
    let mut rounds = Vec::with_capacity(timing.rounds);
    for i in 0..timing.rounds {
        rep.stage(
            format!("{} · 第 {} 轮", spec.name, i + 1),
            (i + 1) as f64 / phases,
        );
        rounds.push(run_for(timing.round)?);
        cancel.check()?;
    }
    let value = median(&rounds);
    let sub = SubResult {
        id: spec.id.into(),
        name: spec.name.into(),
        value,
        unit: spec.unit.into(),
        lower_is_better: spec.lower_is_better,
        rounds,
    };
    rep.finish(&sub);
    Ok(sub)
}

pub fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// 单线程一直跑到截止时间:`step` 每次做一小块活(几毫秒),返回这一块的工作量,出错立刻停。
/// 返回(总工作量, 实际用时秒)。
pub fn run_until(
    duration: Duration,
    cancel: &CancelToken,
    mut step: impl FnMut() -> Result<f64, Abort>,
) -> Result<(f64, f64), Abort> {
    let start = Instant::now();
    let mut work = 0.0;
    loop {
        cancel.check()?;
        work += step()?;
        let elapsed = start.elapsed();
        if elapsed >= duration {
            return Ok((work, elapsed.as_secs_f64()));
        }
    }
}

/// 多线程一起跑到截止时间:`inputs` 里每一项起一个线程,线程里先 `init` 准备(绑核、建数据、
/// 开句柄都在这做),再反复 `step`,每次返回这一步的工作量。被取消、到时间或任何一个线程出错
/// (其余线程跟着停)就收工。
///
/// 返回 所有线程的总工作量 ÷ 墙钟用时(从起线程前算到全部线程收尾)。
pub fn parallel_rate<I: Send, S>(
    inputs: Vec<I>,
    duration: Duration,
    cancel: &CancelToken,
    init: impl Fn(I) -> Result<S, Abort> + Sync,
    step: impl Fn(&mut S) -> Result<u64, Abort> + Sync,
) -> Result<f64, Abort> {
    let total = AtomicU64::new(0);
    let stop = AtomicBool::new(false);
    let error: Mutex<Option<Abort>> = Mutex::new(None);
    let start = Instant::now();
    let deadline = start + duration;
    std::thread::scope(|s| {
        for input in inputs {
            let (init, step, total, stop, error) = (&init, &step, &total, &stop, &error);
            s.spawn(move || {
                let fail = |e: Abort| {
                    stop.store(true, Ordering::Relaxed);
                    if let Ok(mut slot) = error.lock() {
                        slot.get_or_insert(e);
                    }
                };
                let mut state = match init(input) {
                    Ok(state) => state,
                    Err(e) => return fail(e),
                };
                let mut done = 0u64;
                while Instant::now() < deadline
                    && !cancel.is_cancelled()
                    && !stop.load(Ordering::Relaxed)
                {
                    match step(&mut state) {
                        Ok(n) => done += n,
                        Err(e) => {
                            fail(e);
                            break;
                        }
                    }
                }
                total.fetch_add(done, Ordering::Relaxed);
            });
        }
    });
    let secs = start.elapsed().as_secs_f64();
    if let Some(e) = error.into_inner().ok().flatten() {
        return Err(e);
    }
    cancel.check()?;
    Ok(total.load(Ordering::Relaxed) as f64 / secs)
}

/// 跑一个大项:`body` 往结果里放子项。出错就把这一项标成跳过,已测完的子项和说明照留;
/// 取消原样往上抛。
pub fn category(
    category: Category,
    body: impl FnOnce(&mut CategoryResult) -> Result<(), Abort>,
) -> Result<CategoryResult, Cancelled> {
    let mut result = CategoryResult::new(category);
    match body(&mut result) {
        Ok(()) => Ok(result),
        Err(Abort::Failed(reason)) => {
            result.skipped = Some(reason);
            Ok(result)
        }
        Err(Abort::Cancelled) => Err(Cancelled),
    }
}

/// 跑一整套。返回各大项结果;被取消返回 `Err(Cancelled)`,
/// 硬盘测试文件在任何情况下都会被删掉。
pub fn run(
    opts: &BenchOptions,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Vec<CategoryResult>, Cancelled> {
    let timing = Timing::for_options(opts);
    let total_subs = opts
        .categories
        .iter()
        .map(|c| sub_count(*c))
        .sum::<usize>()
        .max(1);
    let mut done_subs = 0;
    let mut results = Vec::new();

    for &category in &opts.categories {
        cancel.check()?;
        let mut rep = Reporter {
            category,
            total_subs,
            done_subs,
            last: done_subs as f64 / total_subs as f64,
            current: None,
            callback: on_progress,
        };
        let result = match category {
            Category::Cpu => cpu::run(timing, cancel, &mut rep),
            Category::Memory => memory::run(timing, cancel, &mut rep),
            Category::Disk => disk::run(opts, timing, cancel, &mut rep),
            Category::Gpu => gpu::run(opts, timing, cancel, &mut rep),
        }?;
        // 中途跳过的,没跑的子项也算走完;已经 finish 过的不重复算
        done_subs += sub_count(category);
        results.push(result);
    }
    Ok(results)
}

fn sub_count(c: Category) -> usize {
    match c {
        Category::Cpu => cpu::SUBTESTS.len(),
        Category::Memory => memory::SUBTESTS.len(),
        Category::Disk => disk::SUBTESTS.len(),
        Category::Gpu => gpu::SUBTESTS.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 中位数() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&[]), 0.0);
    }

    const SPEC: SubSpec = SubSpec {
        id: "test",
        name: "测试",
        unit: "次/秒",
        lower_is_better: false,
    };

    const TIMING: Timing = Timing {
        warmup: Duration::from_millis(1),
        round: Duration::from_millis(1),
        rounds: 3,
    };

    /// 最后一轮跑着跑着被取消:不能把半截的这一轮当结果交出去
    #[test]
    fn 最后一轮被取消不出结果() {
        let cancel = CancelToken::new();
        let mut calls = 0;
        let mut finished = 0;
        let mut sink = |p: Progress| finished += usize::from(p.finished.is_some());
        let mut rep = Reporter::for_test(&mut sink);
        let r = measure(SPEC, TIMING, &cancel, &mut rep, |_| {
            calls += 1;
            if calls == 4 {
                cancel.cancel();
            }
            Ok(1.0)
        });
        assert_eq!(r.unwrap_err(), Abort::Cancelled);
        assert_eq!(calls, 4);
        assert_eq!(finished, 0);
    }

    #[test]
    fn 出错的大项保留已测子项() {
        let cancel = CancelToken::new();
        let mut sink = |_| {};
        let mut rep = Reporter::for_test(&mut sink);
        let r = category(Category::Disk, |r| {
            r.subtests
                .push(measure(SPEC, TIMING, &cancel, &mut rep, |_| Ok(2.0))?);
            measure(SPEC, TIMING, &cancel, &mut rep, |_| {
                Err(Abort::failed("坏了"))
            })?;
            Ok(())
        })
        .unwrap();
        assert_eq!(r.subtests.len(), 1);
        assert_eq!(r.subtests[0].value, 2.0);
        assert_eq!(r.skipped.as_deref(), Some("坏了"));
    }

    #[test]
    fn 大项被取消往上抛() {
        let r = category(Category::Cpu, |_| Err(Abort::Cancelled));
        assert_eq!(r.unwrap_err(), Cancelled);
    }

    /// 进度条只进不退:子项内部阶段的 part 比之前报过的小(比如准备阶段之后的预热从 0 报起),
    /// 照旧停在原处
    #[test]
    fn 进度不倒退() {
        let mut seen = Vec::new();
        let mut sink = |p: Progress| seen.push(p.fraction);
        let mut rep = Reporter {
            category: Category::Cpu,
            total_subs: 8,
            done_subs: 0,
            last: 0.0,
            current: None,
            callback: &mut sink,
        };
        let cancel = CancelToken::new();
        rep.stage("准备", 0.2);
        measure(SPEC, TIMING, &cancel, &mut rep, |_| Ok(1.0)).unwrap();
        rep.stage("准备", 0.9);
        // 换下一项时 run 按 sub_count 补齐
        let mut rep = Reporter {
            category: Category::Memory,
            total_subs: 8,
            done_subs: 4,
            last: 0.5,
            current: None,
            callback: &mut sink,
        };
        rep.stage("开始", 0.0);
        rep.stage("回退的阶段", 0.0);
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "进度倒退:{seen:?}");
        assert_eq!(*seen.last().unwrap(), 0.5);
    }

    #[test]
    fn 多线程一个线程出错其余立刻停() {
        let cancel = CancelToken::new();
        let start = Instant::now();
        let r = parallel_rate(
            (0..4).collect(),
            Duration::from_secs(10),
            &cancel,
            Ok,
            |t: &mut i32| {
                if *t == 2 {
                    return Err(Abort::failed("线程 2 出错"));
                }
                std::thread::sleep(Duration::from_millis(1));
                Ok(1)
            },
        );
        assert_eq!(r.unwrap_err(), Abort::failed("线程 2 出错"));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn 多线程速率按墙钟算() {
        let cancel = CancelToken::new();
        let r = parallel_rate(vec![(); 2], Duration::from_millis(50), &cancel, Ok, |_| {
            std::thread::sleep(Duration::from_millis(1));
            Ok(1)
        })
        .unwrap();
        // 两个线程每毫秒各一次,理论 2000 次/秒;sleep 只会更长
        assert!(r > 100.0 && r < 2100.0, "{r}");
    }
}
