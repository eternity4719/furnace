//! 跑分的选项、进度和结果。结果整体序列化成 JSON 存历史记录。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// 四个大项
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Cpu,
    Memory,
    Disk,
    Gpu,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Cpu,
        Category::Memory,
        Category::Disk,
        Category::Gpu,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Cpu => "处理器",
            Category::Memory => "内存",
            Category::Disk => "硬盘",
            Category::Gpu => "显卡",
        }
    }

    pub fn parse(s: &str) -> Option<Category> {
        match s.to_ascii_lowercase().as_str() {
            "cpu" => Some(Category::Cpu),
            "memory" | "mem" => Some(Category::Memory),
            "disk" => Some(Category::Disk),
            "gpu" => Some(Category::Gpu),
            _ => None,
        }
    }
}

/// 跑分选项
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BenchOptions {
    /// 要跑的大项,按给定顺序跑
    pub categories: Vec<Category>,
    /// 硬盘测试的目录;不给就用系统临时目录
    pub disk_dir: Option<PathBuf>,
    /// 硬盘测试文件大小(MiB),默认 1024
    pub disk_size_mb: u64,
    /// 用哪块显卡(`gpu::list_adapters` 里的序号);不给就默认挑独显
    pub gpu_index: Option<usize>,
    /// 快速模式:预热和每轮时间缩短,只给调试用,分数不准
    pub quick: bool,
}

impl Default for BenchOptions {
    fn default() -> Self {
        Self {
            categories: Category::ALL.to_vec(),
            disk_dir: None,
            disk_size_mb: 1024,
            gpu_index: None,
            quick: false,
        }
    }
}

/// 每个子项的计时口径:预热一次,再跑几轮取中位数
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub warmup: Duration,
    pub round: Duration,
    pub rounds: usize,
}

impl Timing {
    pub fn for_options(opts: &BenchOptions) -> Self {
        if opts.quick {
            Timing {
                warmup: Duration::from_millis(200),
                round: Duration::from_millis(500),
                rounds: 3,
            }
        } else {
            Timing {
                warmup: Duration::from_secs(1),
                round: Duration::from_secs(3),
                rounds: 3,
            }
        }
    }
}

/// 一个子项的结果
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SubResult {
    /// 稳定的标识,如 `cpu.int.single`,历史对比按它对齐
    pub id: String,
    pub name: String,
    /// 原始数据(中位数)
    pub value: f64,
    /// 单位,如 `GB/s`、`IOPS`
    pub unit: String,
    /// 延迟类是越小越好
    pub lower_is_better: bool,
    /// 3 轮的原始值,方便看波动
    pub rounds: Vec<f64>,
}

/// 一个大项的结果
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CategoryResult {
    pub category: Category,
    pub name: String,
    pub subtests: Vec<SubResult>,
    /// 跳过的原因(比如没有可用显卡)
    pub skipped: Option<String>,
    /// 补充说明(比如测的是哪块盘、哪块显卡)
    pub detail: Option<String>,
}

impl CategoryResult {
    /// 空结果,各项测试往里放子项
    pub fn new(category: Category) -> Self {
        Self {
            category,
            name: category.name().into(),
            subtests: Vec::new(),
            skipped: None,
            detail: None,
        }
    }

    /// 整项跳过,一个子项都没测
    pub fn skipped(category: Category, reason: impl Into<String>) -> Self {
        Self {
            skipped: Some(reason.into()),
            ..Self::new(category)
        }
    }
}

/// 跑分进度,通过回调推给界面 / 命令行
#[derive(Serialize, Clone, Debug)]
pub struct Progress {
    pub category: Category,
    /// 当前在做什么,如 `整数运算(多核)· 第 2 轮`
    pub stage: String,
    /// 正在测的子项标识(如 `cpu.int.multi`);准备阶段没有
    pub subtest: Option<String>,
    /// 整体进度 0~1
    pub fraction: f64,
    /// 刚跑完的子项(没有就是 None)
    pub finished: Option<SubResult>,
}

/// 一次完整跑分的记录(存历史、导出都用它)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BenchRecord {
    /// 记录编号,按开始时间生成,如 `20261130-105656`
    pub id: String,
    pub app_version: String,
    /// 测试方法版本([`crate::BENCH_VERSION`]);版本不同的两次结果不能直接比
    pub bench_version: u32,
    pub started_at: String,
    pub finished_at: String,
    /// 跑分时的配置摘要(不含任何序列号)
    pub machine: MachineSummary,
    /// 各项实测值。不折算分数、不汇总:单位各不相同,加在一起没有意义
    pub categories: Vec<CategoryResult>,
    /// 跑分前检测出的提示
    pub warnings: Vec<String>,
    /// 跑分期间的频率和温度;0.1.1 及以前的记录没有
    #[serde(default)]
    pub sensors: Option<crate::monitor::SensorReport>,
}

/// 配置摘要,分享图和历史记录里用
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MachineSummary {
    pub cpu: Option<String>,
    pub gpu: Option<String>,
    pub memory: Option<String>,
    pub disk: Option<String>,
    pub os: Option<String>,
}
