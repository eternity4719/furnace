//! 数据模型。所有"可能读不到"的字段都是 `Option`,读不到就是 `None`,界面上显示"未知"。

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct HardwareInfo {
    /// 整机型号(品牌机、笔记本才有意义;组装机通常是占位符,为 None)
    #[serde(default)]
    pub computer: Option<Computer>,
    pub cpu: Option<Cpu>,
    pub motherboard: Option<Motherboard>,
    pub memory: Option<Memory>,
    pub gpus: Vec<Gpu>,
    pub disks: Vec<Disk>,
    pub displays: Vec<Display>,
    /// 物理网卡(不含虚拟网卡;不采集 MAC 地址)
    #[serde(default)]
    pub network: Vec<NetAdapter>,
    /// 声卡(不含虚拟声卡)
    #[serde(default)]
    pub audio: Vec<AudioDevice>,
    pub os: Option<Os>,
    /// 台式机没有电池,为 `None`
    pub battery: Option<Battery>,
    /// 采集失败的项和原因
    pub errors: Vec<CollectError>,
    /// 采集时间(本地时间,`YYYY-MM-DD HH:MM:SS`)
    pub collected_at: String,
    /// 采集耗时(毫秒)
    pub elapsed_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CollectError {
    pub section: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Computer {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct NetAdapter {
    pub name: Option<String>,
    /// 网线插着 / 无线连着
    pub connected: bool,
    /// 当前连接速率(Mbps),没连上为 None
    pub speed_mbps: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AudioDevice {
    pub name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Cpu {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub cores: Option<u32>,
    pub threads: Option<u32>,
    pub base_mhz: Option<u32>,
    pub max_mhz: Option<u32>,
    pub caches: Vec<Cache>,
    /// 支持的指令集,如 `AVX2`、`AVX-512F`
    pub features: Vec<String>,
    pub socket: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Cache {
    /// 1 / 2 / 3
    pub level: u8,
    /// `数据` / `指令` / `统一`
    pub kind: String,
    /// 单个缓存的大小(KB)
    pub size_kb: u32,
    /// 同样的缓存有几份(比如 L1 每个核心一份)
    pub count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Motherboard {
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    /// `YYYY-MM-DD`
    pub bios_date: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Memory {
    pub total_bytes: Option<u64>,
    /// 通道推测,如 `双通道`
    pub channels: Option<String>,
    pub modules: Vec<MemoryModule>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MemoryModule {
    pub slot: Option<String>,
    pub capacity_bytes: Option<u64>,
    /// `DDR4` / `DDR5` 等
    pub kind: Option<String>,
    /// 内存条标称(JEDEC)速率,MT/s
    pub rated_mts: Option<u32>,
    /// 当前实际运行速率,MT/s
    pub configured_mts: Option<u32>,
    pub manufacturer: Option<String>,
    pub part_number: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Gpu {
    pub name: Option<String>,
    pub vendor: Option<String>,
    /// 专用显存(取自 DXGI,不受 WMI 4GB 上限影响)
    pub vram_bytes: Option<u64>,
    pub driver_version: Option<String>,
    /// `YYYY-MM-DD`
    pub driver_date: Option<String>,
    /// 采集时的核心温度(°C);核显、老驱动读不到
    #[serde(default)]
    pub temperature_c: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Disk {
    pub model: Option<String>,
    pub size_bytes: Option<u64>,
    /// `SSD` / `HDD`
    pub media: Option<String>,
    /// `NVMe` / `SATA` / `USB` 等
    pub bus: Option<String>,
    /// `健康` / `警告` / `异常`
    pub health: Option<String>,
    /// 这块盘上的盘符,如 `["C:", "D:"]`
    #[serde(default)]
    pub letters: Vec<String>,
    /// 采集时的温度(°C)。只读固态盘(机械盘休眠时一问就转起来);有的 U 盘、移动硬盘读不到
    #[serde(default)]
    pub temperature_c: Option<f32>,
    /// 每个分区的空间(和 `letters` 一一对应,读不到空间的分区不列)
    #[serde(default)]
    pub partitions: Vec<PartitionSpace>,
    /// 健康详情(通电时间、写入量、剩余寿命);目前只有 NVMe 盘读得到
    #[serde(default)]
    pub health_detail: Option<DiskHealth>,
}

/// 硬盘自己记的健康数据(NVMe 健康日志)
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DiskHealth {
    pub power_on_hours: u64,
    pub power_cycles: u64,
    /// 累计写入、读取(字节)
    pub written_bytes: u64,
    pub read_bytes: u64,
    /// 剩余寿命(%):厂商按写入量估算的寿命用掉多少,100 减去它,最低 0
    pub life_left_percent: u8,
    /// 没正常关机就断电的次数
    pub unsafe_shutdowns: u64,
    /// 数据校验出错的次数,正常是 0
    pub media_errors: u64,
    /// 硬盘自己报的严重警告,0 是没有(备用块不够、过热、变只读等)
    pub critical_warning: u8,
}

impl Disk {
    /// 所有分区加起来的(已用, 总共)字节数;一个分区都没读到返回 None
    pub fn used_space(&self) -> Option<(u64, u64)> {
        if self.partitions.is_empty() {
            return None;
        }
        let total: u64 = self.partitions.iter().map(|p| p.total_bytes).sum();
        let free: u64 = self.partitions.iter().map(|p| p.free_bytes).sum();
        Some((total.saturating_sub(free), total))
    }
}

/// 一个分区的总空间和剩余空间
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PartitionSpace {
    /// 如 `C:`
    pub letter: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Display {
    pub name: Option<String>,
    /// EDID 里的三字母厂商代码,如 `GSM`
    pub manufacturer: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub refresh_hz: Option<u32>,
    /// 对角线尺寸(英寸),从 EDID 算
    pub diagonal_inch: Option<f32>,
    pub primary: bool,
    /// 生产日期(EDID 里写的),如 `2023 年第 12 周`
    #[serde(default)]
    pub manufactured: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Os {
    /// 如 `Windows 11 Pro`
    pub name: Option<String>,
    /// 如 `24H2`
    pub display_version: Option<String>,
    /// 如 `26100.2314`
    pub build: Option<String>,
    /// `YYYY-MM-DD`
    pub install_date: Option<String>,
    /// `64 位` / `ARM64` 等
    pub arch: Option<String>,
}

/// 序列号。**故意不放进 [`HardwareInfo`]**:配置单文字、分享图、历史记录、导出文件都由
/// `HardwareInfo` 生成,序列号只在详情页用户点了才读、只在本机显示,结构上就带不进去。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Serials {
    /// 整机序列号(品牌机、笔记本查保修用);组装机多半是空的
    pub computer: Option<String>,
    pub motherboard: Option<String>,
    pub disks: Vec<NamedSerial>,
    pub memory: Vec<NamedSerial>,
    pub displays: Vec<NamedSerial>,
    pub errors: Vec<CollectError>,
}

/// 一个设备的名称和序列号
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct NamedSerial {
    /// 硬盘型号、内存插槽、显示器型号
    pub name: Option<String>,
    pub serial: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Battery {
    pub name: Option<String>,
    pub design_mwh: Option<u32>,
    pub full_mwh: Option<u32>,
    /// 损耗百分比,0~100
    pub wear_percent: Option<f32>,
}
