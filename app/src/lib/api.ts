// 后端接口:类型和 Rust 那边一一对应(crates/hwinfo/src/model.rs、crates/bench/src/model.rs、
// app/src-tauri/src/commands.rs)。读不到的字段是 null,界面显示"未知"。

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ---------------------------------------------------------------- 硬件配置

export interface Cache {
  level: number;
  /** 数据 / 指令 / 统一 */
  kind: string;
  size_kb: number;
  count: number;
}

export interface Cpu {
  name: string | null;
  vendor: string | null;
  cores: number | null;
  threads: number | null;
  base_mhz: number | null;
  max_mhz: number | null;
  caches: Cache[];
  features: string[];
  socket: string | null;
}

export interface Motherboard {
  manufacturer: string | null;
  product: string | null;
  bios_vendor: string | null;
  bios_version: string | null;
  bios_date: string | null;
}

export interface MemoryModule {
  slot: string | null;
  capacity_bytes: number | null;
  kind: string | null;
  /** 标称速率 MT/s */
  rated_mts: number | null;
  /** 当前运行速率 MT/s */
  configured_mts: number | null;
  manufacturer: string | null;
  part_number: string | null;
}

export interface Memory {
  total_bytes: number | null;
  /** 推测值,如"双通道" */
  channels: string | null;
  modules: MemoryModule[];
}

export interface Gpu {
  name: string | null;
  vendor: string | null;
  vram_bytes: number | null;
  driver_version: string | null;
  driver_date: string | null;
  /** 采集时的核心温度(°C);核显、老驱动读不到 */
  temperature_c: number | null;
}

export interface Disk {
  model: string | null;
  size_bytes: number | null;
  /** SSD / HDD */
  media: string | null;
  /** NVMe / SATA / USB ... */
  bus: string | null;
  /** 健康 / 警告 / 异常 */
  health: string | null;
  /** 如 ["C:", "D:"] */
  letters: string[];
  /** 采集时的温度(°C);有的 U 盘、移动硬盘读不到 */
  temperature_c: number | null;
  /** 每个分区的空间(没有盘符的分区不列) */
  partitions: PartitionSpace[];
  /** 健康详情;目前只有 NVMe 盘读得到 */
  health_detail: DiskHealth | null;
}

/** 硬盘自己记的健康数据(NVMe 健康日志) */
export interface DiskHealth {
  power_on_hours: number;
  power_cycles: number;
  written_bytes: number;
  read_bytes: number;
  /** 剩余寿命 %:100 减去厂商按写入量估算的已用寿命 */
  life_left_percent: number;
  unsafe_shutdowns: number;
  /** 数据校验出错次数,正常是 0 */
  media_errors: number;
  /** 硬盘自己报的严重警告,0 是没有 */
  critical_warning: number;
}

export interface PartitionSpace {
  /** 如 "C:" */
  letter: string;
  total_bytes: number;
  free_bytes: number;
}

export interface Display {
  name: string | null;
  manufacturer: string | null;
  width: number | null;
  height: number | null;
  refresh_hz: number | null;
  diagonal_inch: number | null;
  primary: boolean;
  /** 生产日期(EDID 里写的),如 "2023 年第 12 周" */
  manufactured: string | null;
}

export interface Os {
  name: string | null;
  display_version: string | null;
  build: string | null;
  install_date: string | null;
  arch: string | null;
}

export interface Battery {
  name: string | null;
  design_mwh: number | null;
  full_mwh: number | null;
  wear_percent: number | null;
}

/** 整机型号;组装机为 null */
export interface Computer {
  manufacturer: string | null;
  model: string | null;
}

/** 物理网卡(不含虚拟网卡,不采集 MAC) */
export interface NetAdapter {
  name: string | null;
  connected: boolean;
  /** 当前连接速率 Mbps,没连上为 null */
  speed_mbps: number | null;
}

/** 声卡(不含虚拟声卡) */
export interface AudioDevice {
  name: string | null;
}

export interface CollectError {
  section: string;
  message: string;
}

export interface HardwareInfo {
  /** 品牌机、笔记本才有;组装机为 null */
  computer: Computer | null;
  cpu: Cpu | null;
  motherboard: Motherboard | null;
  memory: Memory | null;
  gpus: Gpu[];
  disks: Disk[];
  displays: Display[];
  network: NetAdapter[];
  audio: AudioDevice[];
  os: Os | null;
  /** 台式机为 null */
  battery: Battery | null;
  errors: CollectError[];
  collected_at: string;
  elapsed_ms: number;
}

// ---------------------------------------------------------------- 跑分

export type Category = "cpu" | "memory" | "disk" | "gpu";

export const CATEGORY_NAMES: Record<Category, string> = {
  cpu: "处理器",
  memory: "内存",
  disk: "硬盘",
  gpu: "显卡",
};

export interface BenchOptions {
  categories: Category[];
  /** 盘根目录,如 "D:\\";null = 系统盘 */
  disk_dir: string | null;
  /** 测试文件大小 MiB:256 / 1024 / 4096 */
  disk_size_mb: number;
  /** list_gpus_for_bench 里的 index;null = 默认独显 */
  gpu_index: number | null;
  quick: boolean;
}

export interface SubResult {
  id: string;
  name: string;
  value: number;
  unit: string;
  lower_is_better: boolean;
  /** 3 轮原始值 */
  rounds: number[];
}

export interface CategoryResult {
  category: Category;
  name: string;
  /** 已测完的子项。跳过的大项也可能带着跳过前测完的那几项 */
  subtests: SubResult[];
  /** 跳过原因;不为 null 时 subtests 可能为空(整项跳过),也可能有一部分(中途跳过) */
  skipped: string | null;
  detail: string | null;
}

export interface Progress {
  category: Category;
  stage: string;
  /** 正在测的子项标识(如 cpu.int.multi);准备阶段为 null */
  subtest: string | null;
  /** 整体进度 0~1 */
  fraction: number;
  /** 刚跑完的子项 */
  finished: SubResult | null;
}

export interface MachineSummary {
  cpu: string | null;
  gpu: string | null;
  memory: string | null;
  disk: string | null;
  os: string | null;
}

export interface BenchRecord {
  id: string;
  app_version: string;
  /** 测试方法版本;不同版本的结果不能直接比 */
  bench_version: number;
  started_at: string;
  finished_at: string;
  machine: MachineSummary;
  /** 各项实测值。不折算分数、不汇总总分:单位各不相同,加在一起没有意义 */
  categories: CategoryResult[];
  warnings: string[];
  /** 跑分期间的频率和温度;0.1.1 及以前的记录没有 */
  sensors?: SensorReport | null;
}

/** 跑分期间每秒一次的读数(bench://sensors);读不到的是 null */
export interface SensorSample {
  /** 处理器实际频率,相对基础频率的百分比,睿频时超过 100 */
  cpu_percent: number | null;
  /** 处理器实际频率 MHz;不知道基础频率时为 null */
  cpu_mhz: number | null;
  /** 最热那块显卡的温度 */
  gpu_c: number | null;
  /** 测试盘的温度 */
  disk_c: number | null;
  /** 多核满载时频率掉得明显(降频);偏热的判断都由后端做,前端不另定阈值 */
  cpu_low: boolean;
  gpu_hot: boolean;
  disk_hot: boolean;
}

/** 跑分期间频率和温度的汇总;各值只统计对应那一项跑的时候 */
export interface SensorReport {
  base_mhz: number | null;
  /** 处理器多核测试期间实际频率的平均和最低(相对基础频率的百分比) */
  cpu_avg_percent: number | null;
  cpu_min_percent: number | null;
  gpu_max_c: number | null;
  disk_max_c: number | null;
  /** 降频、过热的提示 */
  alerts: string[];
}

export type BenchDone =
  /** save_error 不为 null:跑完了但没存进历史(磁盘满、权限等),结果照样显示 */
  | { status: "finished"; record: BenchRecord; save_error: string | null }
  | { status: "cancelled" }
  | { status: "failed"; message: string };

export interface Volume {
  root: string;
  label: string | null;
  free_bytes: number;
  total_bytes: number;
  is_system: boolean;
}

export interface GpuAdapter {
  index: number;
  name: string;
  /** 独立显卡 / 集成显卡 / 虚拟显卡 / 其他 */
  kind: string;
  discrete: boolean;
}

/** 关于页用 */
export interface AppInfo {
  version: string;
  /** 项目主页,如 https://github.com/eternity4719/furnace */
  repository: string;
  /** 历史记录存放目录 */
  data_dir: string | null;
}

/** 一个设备的名称和序列号 */
export interface NamedSerial {
  name: string | null;
  serial: string | null;
}

/** 序列号。故意和 HardwareInfo 分开:配置单、分享图、历史、导出都只用 HardwareInfo,带不进序列号 */
export interface Serials {
  /** 整机序列号(品牌机查保修用);组装机多半没有 */
  computer: string | null;
  motherboard: string | null;
  disks: NamedSerial[];
  memory: NamedSerial[];
  displays: NamedSerial[];
  errors: CollectError[];
}

// ---------------------------------------------------------------- 命令

export const api = {
  getHardwareInfo: () => invoke<HardwareInfo>("get_hardware_info"),
  /** 一键复制用的纯文本配置单 */
  hardwareText: (info: HardwareInfo) => invoke<string>("hardware_text", { info }),
  /** 序列号:详情页点"显示序列号"才读,不进复制、分享图、历史和导出 */
  getSerials: () => invoke<Serials>("get_serials"),
  listDisks: () => invoke<Volume[]>("list_disks_for_bench"),
  listGpus: () => invoke<GpuAdapter[]>("list_gpus_for_bench"),
  /** 跑分前提示(没插电、后台占用高),约 0.5 秒 */
  precheck: () => invoke<string[]>("precheck"),
  startBenchmark: (options: BenchOptions) => invoke<void>("start_benchmark", { options }),
  cancelBenchmark: () => invoke<void>("cancel_benchmark"),
  listHistory: () => invoke<BenchRecord[]>("list_history"),
  deleteHistory: (id: string) => invoke<void>("delete_history", { id }),
  /** 导出到"下载"文件夹,返回文件路径。直接传记录本身,没存进历史的结果也能导出 */
  exportJson: (record: BenchRecord) => invoke<string>("export_json", { record }),
  /** pngBase64 可以带 "data:image/png;base64," 前缀 */
  exportPng: (id: string, pngBase64: string) => invoke<string>("export_png", { id, pngBase64 }),
  /** 在资源管理器里选中文件;只接受导出目录里、本程序导出的文件 */
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  /** 后端现在有没有跑分在进行(界面刷新后用来接回进行中的跑分) */
  benchStatus: () => invoke<{ running: boolean }>("bench_status"),
  /**
   * 用浏览器打开显卡厂商的官方驱动下载页。vendor 就是 Gpu.vendor,
   * 支持 "NVIDIA" / "AMD" / "Intel",别的厂商返回错误。地址写死在后端,程序本身不联网
   */
  openDriverPage: (vendor: string) => invoke<void>("open_driver_page", { vendor }),
  appInfo: () => invoke<AppInfo>("app_info"),
  /** 用浏览器打开项目主页(后端写死的地址) */
  openRepository: () => invoke<void>("open_repository"),
  /** 在资源管理器里打开历史记录目录 */
  openDataDir: () => invoke<void>("open_data_dir"),
};

export function onBenchProgress(cb: (p: Progress) => void): Promise<UnlistenFn> {
  return listen<Progress>("bench://progress", (e) => cb(e.payload));
}

export function onBenchDone(cb: (d: BenchDone) => void): Promise<UnlistenFn> {
  return listen<BenchDone>("bench://done", (e) => cb(e.payload));
}

export function onBenchSensors(cb: (s: SensorSample) => void): Promise<UnlistenFn> {
  return listen<SensorSample>("bench://sensors", (e) => cb(e.payload));
}
