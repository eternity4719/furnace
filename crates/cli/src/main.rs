//! 炉大师命令行工具:`furnace-cli info` / `furnace-cli bench`。

use bench::monitor::{Monitor, SensorReport};
use bench::{BenchOptions, CancelToken, Category, CategoryResult};
use std::io::Write;
use std::process::ExitCode;
use std::sync::OnceLock;

const USAGE: &str = "\
用法:
  furnace-cli info [--json]                 查看硬件配置
  furnace-cli bench [项目...] [选项]         跑分,项目可选 cpu memory disk gpu(默认全部)
      --disk <路径>    硬盘测试位置,如 D:\\(默认系统盘)
      --size <MB>      硬盘测试文件大小,默认 1024
      --gpu <序号>     用哪块显卡(见 --list)
      --quick          快速模式(每项时间缩短,只用来调试,分数不准)
      --json           结果输出 JSON
      --list           列出可测试的硬盘和显卡
  跑分中按 Ctrl+C 取消,硬盘测试文件会被删掉。";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("info") => info(&args[1..]),
        Some("bench") => bench_cmd(&args[1..]),
        None | Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        // 打错子命令要返回非 0,脚本才发现得了
        Some(other) => usage_error(&format!("不认识的命令:{other}")),
    }
}

fn info(args: &[String]) -> ExitCode {
    let info = hwinfo::collect();
    if args.iter().any(|a| a == "--json") {
        match serde_json::to_string_pretty(&info) {
            Ok(json) => println!("{json}"),
            Err(e) => {
                eprintln!("序列化失败:{e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        print!("{}", hwinfo::to_text(&info));
        eprintln!("采集耗时 {} ms", info.elapsed_ms);
    }
    ExitCode::SUCCESS
}

static CANCEL: OnceLock<CancelToken> = OnceLock::new();

fn bench_cmd(args: &[String]) -> ExitCode {
    let mut opts = BenchOptions {
        categories: Vec::new(),
        ..Default::default()
    };
    let mut json = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--quick" => opts.quick = true,
            "--json" => json = true,
            "--list" => {
                list();
                return ExitCode::SUCCESS;
            }
            "--disk" => match it.next().filter(|s| !s.starts_with("--")) {
                Some(dir) => opts.disk_dir = Some(dir.into()),
                None => return usage_error("--disk 后面要跟测试位置,如 D:\\"),
            },
            "--size" => match it.next().and_then(|s| s.parse().ok()) {
                Some(mb) if SIZE_RANGE_MB.contains(&mb) => opts.disk_size_mb = mb,
                _ => {
                    return usage_error(&format!(
                        "--size 后面要跟 {} 到 {} 之间的数字(MB)",
                        SIZE_RANGE_MB.start(),
                        SIZE_RANGE_MB.end()
                    ));
                }
            },
            "--gpu" => match it.next().and_then(|s| s.parse().ok()) {
                Some(i) => opts.gpu_index = Some(i),
                None => return usage_error("--gpu 后面要跟序号"),
            },
            "all" => opts.categories = Category::ALL.to_vec(),
            other => match Category::parse(other) {
                Some(c) if !opts.categories.contains(&c) => opts.categories.push(c),
                Some(_) => {}
                None => return usage_error(&format!("不认识的参数:{other}")),
            },
        }
    }
    if opts.categories.is_empty() {
        opts.categories = Category::ALL.to_vec();
    }
    // 显卡序号越界时别悄悄换成默认显卡
    if let Some(i) = opts.gpu_index
        && opts.categories.contains(&Category::Gpu)
    {
        let count = bench::gpu::list_adapters().len();
        if i >= count {
            return usage_error(&format!("没有序号 {i} 的显卡,共 {count} 块(见 --list)"));
        }
    }

    let cancel = CANCEL.get_or_init(CancelToken::new).clone();
    install_ctrl_c();

    for w in bench::precheck::run() {
        eprintln!("提示:{w}");
    }
    // 进度行原地刷新:新内容比上一行短时补空格盖掉残字,宽度按终端显示宽度算(中文占两格)
    let mut last_width = 0usize;
    let base_mhz = hwinfo::collect().cpu.and_then(|c| c.base_mhz);
    let monitor = Monitor::start(&opts, base_mhz, |_| {});
    let result = bench::run(&opts, &cancel, &mut |p| {
        monitor.track(&p);
        let line = match &p.finished {
            Some(s) => format!("  {:<22} {:>12.2} {}", s.name, s.value, s.unit),
            None => format!("[{:>3.0}%] {}", p.fraction * 100.0, p.stage),
        };
        let width = display_width(&line);
        let pad = " ".repeat(last_width.saturating_sub(width));
        if p.finished.is_some() {
            eprintln!("\r{line}{pad}");
            last_width = 0;
        } else {
            eprint!("\r{line}{pad}");
            last_width = width;
        }
        let _ = std::io::stderr().flush();
    });
    eprintln!();
    let sensors = monitor.finish();

    let categories = match result {
        Ok(c) => c,
        Err(_) => {
            eprintln!("已取消,临时文件已清理。");
            return ExitCode::from(130);
        }
    };
    if json {
        let out = serde_json::json!({
            "bench_version": bench::BENCH_VERSION,
            "categories": categories,
            "sensors": sensors,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        print_summary(&categories);
        print_sensors(&sensors);
    }
    ExitCode::SUCCESS
}

fn print_summary(categories: &[CategoryResult]) {
    println!();
    for c in categories {
        match &c.skipped {
            Some(reason) => println!("【{}】跳过:{reason}", c.name),
            None => println!("【{}】", c.name),
        }
        if let Some(d) = &c.detail {
            println!("  {d}");
        }
        for s in &c.subtests {
            let rounds: Vec<String> = s.rounds.iter().map(|r| format!("{r:.2}")).collect();
            let better = if s.lower_is_better {
                "越低越好"
            } else {
                "越高越好"
            };
            println!(
                "  {:<22} {:>12.2} {:<6} {better}   [{}]",
                s.name,
                s.value,
                s.unit,
                rounds.join(", ")
            );
        }
    }
}

/// 跑分期间的频率和温度;一样都没读到就不打印
fn print_sensors(s: &SensorReport) {
    let mut lines = Vec::new();
    if let (Some(avg), Some(min)) = (s.cpu_avg_percent, s.cpu_min_percent) {
        lines.push(format!(
            "  处理器多核满载实际频率:平均 {avg:.0}%,最低 {min:.0}%(相对基础频率)"
        ));
    }
    if let Some(c) = s.gpu_max_c {
        lines.push(format!("  显卡最高温度:{c:.0} °C"));
    }
    if let Some(c) = s.disk_max_c {
        lines.push(format!("  硬盘最高温度:{c:.0} °C"));
    }
    if lines.is_empty() && s.alerts.is_empty() {
        return;
    }
    println!("【频率和温度】");
    for l in lines {
        println!("{l}");
    }
    for a in &s.alerts {
        println!("  注意:{a}");
    }
}

fn list() {
    println!("可测试的硬盘分区:");
    for v in bench::disk::list_volumes() {
        println!(
            "  {} {}  剩余 {} / 共 {}{}",
            v.root,
            v.label.as_deref().unwrap_or(""),
            hwinfo::parse::format_decimal(v.free_bytes),
            hwinfo::parse::format_decimal(v.total_bytes),
            if v.is_system { "  (系统盘)" } else { "" }
        );
    }
    println!("可用显卡:");
    for a in bench::gpu::list_adapters() {
        println!("  [{}] {}({})", a.index, a.name, a.kind);
    }
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("{msg}\n\n{USAGE}");
    ExitCode::from(2)
}

/// 硬盘测试文件大小的允许范围(MB)
const SIZE_RANGE_MB: std::ops::RangeInclusive<u64> = 64..=65536;

/// 终端里的显示宽度:中日韩文字和全角符号占两格
fn display_width(s: &str) -> usize {
    s.chars()
        .map(|c| if (c as u32) >= 0x2E80 { 2 } else { 1 })
        .sum()
}

/// 第一次 Ctrl+C 只置取消标记,让跑分自己收尾后退出;第二次交还给系统默认处理(直接结束进程),
/// 免得卡在不检查取消的地方(采集硬件、显卡初始化)时怎么按都停不下来。
/// 关窗口、强行结束时来不及收尾,硬盘测试文件靠"关闭即删除"由系统删掉。
#[cfg(windows)]
fn install_ctrl_c() {
    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    use windows::core::BOOL;
    unsafe extern "system" fn handler(_ctrl: u32) -> BOOL {
        let Some(c) = CANCEL.get() else {
            return BOOL::from(false);
        };
        if c.is_cancelled() {
            return BOOL::from(false);
        }
        eprintln!("\n正在取消,再按一次 Ctrl+C 强制退出……");
        c.cancel();
        BOOL::from(true)
    }
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(handler), true);
    }
}

#[cfg(not(windows))]
fn install_ctrl_c() {}
