//! 纯解析逻辑:不碰系统接口,全部可以用写死的样例数据单元测试。

use crate::DiskHealth;

/// BIOS/主板里常见的"没填"占位字符串,当作未知
const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "to be filled by oem",
    "default string",
    "system manufacturer",
    "system product name",
    "system version",
    "all series",
    "not applicable",
    "not specified",
    "not available",
    "o.e.m.",
    "oem",
    "none",
    "n/a",
    "na",
    "unknown",
    "undefined",
    "0",
    "123456789",
];

/// 去掉首尾空白、把连续空白压成一个;空串和 OEM 占位符返回 `None`。
pub fn clean(s: &str) -> Option<String> {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = joined.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    if trimmed.is_empty() || PLACEHOLDERS.contains(&trimmed.to_ascii_lowercase().as_str()) {
        return None;
    }
    Some(trimmed.to_string())
}

/// `Option<String>` 版本的 [`clean`]。
pub fn clean_opt(s: Option<String>) -> Option<String> {
    s.as_deref().and_then(clean)
}

/// 序列号:在 [`clean`] 之外再挡掉 BIOS 里常见的假序列号
/// (`System Serial Number`、`Default string`、`0000000000`、`FFFFFFFF` 这类)。
pub fn serial(s: &str) -> Option<String> {
    let v = clean(s)?;
    // 序列号只会是可见 ASCII;读到乱码说明读错了地方,宁可不显示
    if !v.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
        return None;
    }
    let lower = v.to_ascii_lowercase();
    let fake = ["serial", "o.e.m", "oem", "default", "filled by", "chassis"]
        .iter()
        .any(|w| lower.contains(w));
    // 全是同一个字符(000000、FFFF、....)或太短的都不是真的
    let mut chars = v.chars().filter(|c| !c.is_whitespace());
    let first = chars.next();
    let same = first.is_some_and(|f| chars.all(|c| c == f));
    (!fake && !same && v.len() >= 4).then_some(v)
}

/// 解析 NVMe 健康日志(日志页 02h)。拿复合温度(开尔文)核对:不在 0~100 °C 之间说明数据不对,
/// 返回 None(按错的查询方式拿回来的是别的数据)。
pub fn nvme_health(log: &[u8]) -> Option<DiskHealth> {
    if log.len() < 512 {
        return None;
    }
    let kelvin = u16::from_le_bytes([log[1], log[2]]);
    if !(273..=373).contains(&kelvin) {
        return None;
    }
    // 计数都是 16 字节小端整数,正常远不到 u64;超了说明数据读坏了,整份不要
    let count = |at: usize| -> Option<u64> {
        let mut b = [0u8; 16];
        b.copy_from_slice(&log[at..at + 16]);
        u64::try_from(u128::from_le_bytes(b)).ok()
    };
    // 读写量的单位是"1000 个 512 字节"
    const UNIT: u64 = 512_000;
    Some(DiskHealth {
        critical_warning: log[0],
        life_left_percent: 100u8.saturating_sub(log[5]),
        read_bytes: count(32)?.saturating_mul(UNIT),
        written_bytes: count(48)?.saturating_mul(UNIT),
        power_cycles: count(112)?,
        power_on_hours: count(128)?,
        unsafe_shutdowns: count(144)?,
        media_errors: count(160)?,
    })
}

/// NVMe 的 EUI-64 编号(`0025_3851_4150_1234.`):WMI 拿它当硬盘序列号,但不是标签上印的那串
pub fn is_eui64(s: &str) -> bool {
    let groups: Vec<&str> = s.trim_end_matches('.').split('_').collect();
    groups.len() >= 4
        && groups
            .iter()
            .all(|g| g.len() == 4 && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `Option<String>` 版本的 [`serial`]。
pub fn serial_opt(s: Option<String>) -> Option<String> {
    s.as_deref().and_then(serial)
}

/// CPU 厂商:WMI 和 CPUID 给的都是 `AuthenticAMD` / `GenuineIntel` 这种。
pub fn cpu_vendor(raw: &str) -> Option<String> {
    let v = clean(raw)?;
    Some(
        match v.as_str() {
            "AuthenticAMD" | "AMD" => "AMD",
            "GenuineIntel" | "Intel" => "Intel",
            "HygonGenuine" => "海光",
            "CentaurHauls" | "Shanghai" => "兆芯",
            _ => return Some(v),
        }
        .to_string(),
    )
}

/// 内存类型。先看 `SMBIOSMemoryType`(DDR5 只在这里有),认不出再看老的 `MemoryType`。
pub fn memory_type(smbios: Option<u32>, legacy: Option<u32>) -> Option<&'static str> {
    let by_smbios = smbios.and_then(|t| match t {
        18 => Some("DDR"),
        19 => Some("DDR2"),
        24 => Some("DDR3"),
        26 => Some("DDR4"),
        27 => Some("LPDDR"),
        28 => Some("LPDDR2"),
        29 => Some("LPDDR3"),
        30 => Some("LPDDR4"),
        34 => Some("DDR5"),
        35 => Some("LPDDR5"),
        _ => None,
    });
    by_smbios.or_else(|| {
        legacy.and_then(|t| match t {
            20 => Some("DDR"),
            21 => Some("DDR2"),
            24 => Some("DDR3"),
            26 => Some("DDR4"),
            _ => None,
        })
    })
}

/// 内存条厂商:有的主板只给 JEDEC 编码(如 `80CE`),常见的翻成名字,其余原样返回。
pub fn memory_vendor(raw: &str) -> Option<String> {
    let cleaned = clean(raw)?;
    let key = cleaned.to_ascii_uppercase();
    let key = key.trim_start_matches("0X");
    let name = match key {
        "80CE" | "CE00000000000000" => "Samsung",
        "80AD" | "AD00000000000000" => "SK hynix",
        "802C" | "2C00000000000000" => "Micron",
        "859B" => "Crucial",
        "0198" | "9801" => "Kingston",
        "04CB" | "CB04" => "ADATA",
        "04CD" | "CD04" => "G.Skill",
        "029E" | "9E02" => "Corsair",
        _ => return Some(cleaned),
    };
    Some(name.to_string())
}

/// 通道推测:插槽名或 BankLabel 里带 `Channel A` / `ChannelB` 这类字样就按不同通道数算;
/// Intel 12 代起常见 `Controller0-ChannelA-DIMM1` / `Controller1-ChannelA-DIMM1`,两个控制器各一个
/// A 通道,所以按"控制器号 + 通道字母"一起去重。都没有就按条数猜(1 条单通道,2 条及以上双通道)。
/// 板载 LPDDR(类型以 `LP` 开头)的通道和条数对不上,不推测。
/// 返回值带"(推测)"由界面决定,这里只给结论。
pub fn guess_channels(labels: &[String], kinds: &[&str]) -> Option<String> {
    if labels.is_empty()
        || kinds
            .iter()
            .any(|k| k.to_ascii_uppercase().starts_with("LP"))
    {
        return None;
    }
    let mut channels: Vec<(Option<String>, char)> = Vec::new();
    for label in labels {
        let upper = label.to_ascii_uppercase();
        let Some(channel) = after_keyword(&upper, "CHANNEL")
            .chars()
            .next()
            .filter(|c| c.is_ascii_alphanumeric())
        else {
            continue;
        };
        let controller: String = after_keyword(&upper, "CONTROLLER")
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        let key = ((!controller.is_empty()).then_some(controller), channel);
        if !channels.contains(&key) {
            channels.push(key);
        }
    }
    let n = if channels.is_empty() {
        labels.len().min(2)
    } else {
        channels.len()
    };
    Some(
        match n {
            1 => "单通道",
            2 => "双通道",
            3 => "三通道",
            4 => "四通道",
            _ => "多通道",
        }
        .to_string(),
    )
}

/// 关键字后面的内容(跳过分隔符);没有这个关键字返回空串。`text` 要先转成大写。
fn after_keyword<'a>(text: &'a str, keyword: &str) -> &'a str {
    text.find(keyword).map_or("", |pos| {
        text[pos + keyword.len()..].trim_start_matches([' ', '-', '_'])
    })
}

/// WMI 日期(CIM_DATETIME,如 `20230915000000.000000+000`)取日期部分,转成 `YYYY-MM-DD`。
pub fn cim_date(s: &str) -> Option<String> {
    let digits: String = s.chars().take(8).collect();
    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (&digits[0..4], &digits[4..6], &digits[6..8]);
    let (yn, mn, dn): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if yn < 1980 || !(1..=12).contains(&mn) || !(1..=31).contains(&dn) {
        return None;
    }
    Some(format!("{y}-{m}-{d}"))
}

/// Unix 秒转 UTC 日期 `YYYY-MM-DD`(Howard Hinnant 的 civil_from_days 算法)。
pub fn unix_to_date(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Unix 秒按本地时区偏移(秒,东八区为 `28800`)取日期 `YYYY-MM-DD`。
pub fn unix_to_local_date(secs: u64, offset_secs: i64) -> String {
    let local = (secs as i64).saturating_add(offset_secs).max(0);
    unix_to_date(local as u64)
}

/// 硬盘介质。`MediaType` 3=HDD 4=SSD;没标明但走 NVMe 的一定是 SSD。
pub fn disk_media(media_type: Option<u16>, bus_type: Option<u16>) -> Option<&'static str> {
    match media_type {
        Some(3) => Some("HDD"),
        Some(4) => Some("SSD"),
        Some(5) => Some("SCM"),
        _ if bus_type == Some(17) => Some("SSD"),
        _ => None,
    }
}

/// 硬盘接口(`MSFT_PhysicalDisk.BusType`)。
pub fn disk_bus(bus_type: Option<u16>) -> Option<&'static str> {
    Some(match bus_type? {
        1 => "SCSI",
        3 => "ATA",
        7 => "USB",
        8 => "RAID",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        15 => "文件支持的虚拟盘",
        16 => "存储空间",
        17 => "NVMe",
        _ => return None,
    })
}

/// 硬盘健康(`MSFT_PhysicalDisk.HealthStatus`):0 健康,1 警告,2 异常。
pub fn disk_health(status: Option<u16>) -> Option<&'static str> {
    match status? {
        0 => Some("健康"),
        1 => Some("警告"),
        2 => Some("异常"),
        _ => None,
    }
}

/// 显卡厂商(PCI Vendor ID)。
pub fn pci_vendor(id: u32) -> Option<&'static str> {
    match id {
        0x10DE => Some("NVIDIA"),
        0x1002 | 0x1022 => Some("AMD"),
        0x8086 => Some("Intel"),
        0x5143 => Some("Qualcomm"),
        0x1414 => Some("Microsoft"),
        0x15AD => Some("VMware"),
        0x1AB8 => Some("Parallels"),
        0x80EE => Some("VirtualBox"),
        _ => None,
    }
}

/// NVIDIA 驱动的 Windows 版本号(如 `32.0.16.1742`)换算成 NVIDIA 官网版本(`617.42`):
/// 取最后两段拼起来的末 5 位数字。
pub fn nvidia_driver_version(win: &str) -> Option<String> {
    let parts: Vec<&str> = win.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let tail = format!("{}{:0>4}", parts[2], parts[3]);
    if tail.len() < 5 || !tail.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let last5 = &tail[tail.len() - 5..];
    Some(format!("{}.{}", &last5[..3], &last5[3..]))
}

/// 显卡要不要列出来:软件渲染器、没装驱动时的基本显示适配器、远程桌面的虚拟显卡都不算。
pub fn is_real_gpu(name: &str, software_flag: bool) -> bool {
    const VIRTUAL: &[&str] = &[
        "microsoft basic render driver",
        "microsoft basic display adapter",
        "microsoft remote display adapter",
    ];
    let lower = name.to_ascii_lowercase();
    !software_flag && !VIRTUAL.iter().any(|v| lower.contains(v))
}

/// PnP 设备路径(如 `PCI\VEN_10DE&DEV_2803&...`)里的 PCI 厂商 ID。
pub fn pnp_vendor_id(pnp_id: &str) -> Option<u32> {
    let upper = pnp_id.to_ascii_uppercase();
    let pos = upper.find("VEN_")?;
    let hex = upper.get(pos + 4..pos + 8)?;
    u32::from_str_radix(hex, 16).ok()
}

/// 整机型号:技嘉、微星等组装机的 `Win32_ComputerSystem.Model` 常填主板型号
/// (`B550 AORUS ELITE`、`MS-7C91`),和 `Win32_BaseBoard.Product` 相同或互为子串时当作没有整机。
/// 太短(不到 4 个字符)的主板型号不做子串比较,免得误伤。
pub fn computer_model(model: &str, board_product: Option<&str>) -> Option<String> {
    let model = clean(model)?;
    let Some(board) = board_product.and_then(clean) else {
        return Some(model);
    };
    let (m, b) = (model.to_ascii_lowercase(), board.to_ascii_lowercase());
    let (short, long) = if m.len() <= b.len() {
        (&m, &b)
    } else {
        (&b, &m)
    };
    if m == b || (short.len() >= 4 && long.contains(short.as_str())) {
        return None;
    }
    Some(model)
}

/// Windows 11 的注册表 `ProductName` 还写着 "Windows 10",按 Build 号纠正。
pub fn os_name(product_name: &str, build: Option<u32>) -> String {
    let name = product_name.trim();
    if build.is_some_and(|b| b >= 22000) && name.contains("Windows 10") {
        return name.replacen("Windows 10", "Windows 11", 1);
    }
    name.to_string()
}

/// 电池损耗百分比 = 1 - 满充容量 / 设计容量。数据不合理(设计容量为 0)返回 `None`。
pub fn battery_wear(design: u32, full: u32) -> Option<f32> {
    if design == 0 {
        return None;
    }
    let wear = (1.0 - full as f64 / design as f64) * 100.0;
    Some(wear.clamp(0.0, 100.0) as f32)
}

/// 缓存原始记录:(级别, 类型代码, 大小字节)。类型代码按 Windows `PROCESSOR_CACHE_TYPE`:
/// 0 统一、1 指令、2 数据、3 Trace。
pub type RawCache = (u8, i32, u32);

/// 把每个缓存实例汇总成"级别 + 类型 + 单个大小 → 份数",按级别、数据在前排好。
pub fn aggregate_caches(raw: &[RawCache]) -> Vec<crate::Cache> {
    let mut out: Vec<crate::Cache> = Vec::new();
    for &(level, kind, size) in raw {
        let kind = match kind {
            0 => "统一",
            1 => "指令",
            2 => "数据",
            _ => continue,
        };
        let size_kb = size / 1024;
        match out
            .iter_mut()
            .find(|c| c.level == level && c.kind == kind && c.size_kb == size_kb)
        {
            Some(c) => c.count += 1,
            None => out.push(crate::Cache {
                level,
                kind: kind.to_string(),
                size_kb,
                count: 1,
            }),
        }
    }
    let order = |k: &str| match k {
        "数据" => 0,
        "指令" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| {
        (a.level, order(&a.kind), a.size_kb).cmp(&(b.level, order(&b.kind), b.size_kb))
    });
    out
}

/// 从 EDID 里解析出的显示器信息。
#[derive(Debug, Clone, PartialEq)]
pub struct EdidInfo {
    /// 三字母厂商代码
    pub manufacturer: Option<String>,
    /// 描述符 0xFC 里的型号名;没有就取最后一个 0xFE 字符串(笔记本内屏常这样)
    pub name: Option<String>,
    /// 对角线英寸,保留一位小数
    pub diagonal_inch: Option<f32>,
    /// 序列号:描述符 0xFF 的文本;没有就取基本块第 12~15 字节的数字序列号
    pub serial: Option<String>,
    /// 生产日期,如 `2023 年第 12 周`;只写了年份时是 `2023 年`
    pub manufactured: Option<String>,
}

/// 解析 EDID 基本块(前 128 字节)。头不对返回 `None`。
pub fn parse_edid(edid: &[u8]) -> Option<EdidInfo> {
    const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    if edid.len() < 128 || edid[..8] != HEADER {
        return None;
    }

    // 厂商:两个字节里 3 个 5 位字母,1 = 'A'
    let code = u16::from_be_bytes([edid[8], edid[9]]);
    let letters: Option<String> = [10u16, 5, 0]
        .iter()
        .map(|shift| {
            let v = ((code >> shift) & 0x1F) as u8;
            (1..=26).contains(&v).then(|| (b'A' + v - 1) as char)
        })
        .collect();

    // 四个 18 字节描述符:像素时钟非零的是详细时序(带毫米级尺寸),否则看标签
    let mut name = None;
    let mut fallback_name = None;
    let mut serial_text = None;
    let mut size_mm: Option<(u32, u32)> = None;
    for i in 0..4 {
        let d = &edid[54 + i * 18..54 + (i + 1) * 18];
        if d[0] != 0 || d[1] != 0 {
            if size_mm.is_none() {
                let w = u32::from(d[12]) | (u32::from(d[14] >> 4) << 8);
                let h = u32::from(d[13]) | (u32::from(d[14] & 0x0F) << 8);
                if w > 0 && h > 0 {
                    size_mm = Some((w, h));
                }
            }
        } else if d[3] == 0xFC {
            name = descriptor_text(d);
        } else if d[3] == 0xFF {
            serial_text = descriptor_text(d).as_deref().and_then(serial);
        } else if d[3] == 0xFE {
            // 有多个 0xFE 时通常第一个是厂商、最后一个是面板型号(如 `B140HAN04.0`)
            fallback_name = descriptor_text(d).or(fallback_name);
        }
    }
    let name = name.or(fallback_name);
    // 没有详细时序尺寸就退回基本参数里的厘米值
    let size_mm = size_mm.or_else(|| {
        let (w, h) = (u32::from(edid[21]), u32::from(edid[22]));
        (w > 0 && h > 0).then_some((w * 10, h * 10))
    });
    let diagonal_inch = size_mm.map(|(w, h)| {
        let mm = ((w * w + h * h) as f64).sqrt();
        ((mm / 25.4 * 10.0).round() / 10.0) as f32
    });

    // 很多显示器不写 0xFF 文本,只在基本块里放一个 32 位数字。占位值(0、01010101、FFFFFFFF)不算,
    // 剩下的和文本序列号走同一道过滤(太短、全同一个字符的不要)
    let number = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
    let numeric = (![0, 0x0101_0101, u32::MAX].contains(&number))
        .then(|| number.to_string())
        .as_deref()
        .and_then(serial);
    let serial = serial_text.or(numeric);

    // 第 16 字节是周(1~54;0 是没写,0xFF 表示第 17 字节是"型号年份"而不是生产年份),第 17 字节是年份 - 1990
    let year = 1990 + u32::from(edid[17]);
    let manufactured = match edid[16] {
        0xFF => None,
        _ if edid[17] < 10 => None,
        0 => Some(format!("{year} 年")),
        w @ 1..=54 => Some(format!("{year} 年第 {w} 周")),
        _ => None,
    };

    Some(EdidInfo {
        manufacturer: letters,
        name,
        diagonal_inch,
        serial,
        manufactured,
    })
}

/// 显示器描述符里的文本(第 5~17 字节,遇到换行或 0 结束)。
fn descriptor_text(d: &[u8]) -> Option<String> {
    let text: String = d[5..18]
        .iter()
        .take_while(|&&b| b != 0x0A && b != 0x00)
        .map(|&b| b as char)
        .collect();
    clean(&text)
}

/// 显示器设备接口路径 `\\?\DISPLAY#GSM5B7F#5&2a1&0&UID4352#{guid}` 换成注册表里
/// `SYSTEM\CurrentControlSet\Enum\DISPLAY\GSM5B7F\5&2a1&0&UID4352\Device Parameters`。
pub fn monitor_registry_path(interface_path: &str) -> Option<String> {
    let mut parts = interface_path.split('#');
    let head = parts.next()?;
    if !head.to_ascii_uppercase().ends_with("DISPLAY") {
        return None;
    }
    let model = parts.next().filter(|s| !s.is_empty())?;
    let instance = parts.next().filter(|s| !s.is_empty())?;
    Some(format!(
        "SYSTEM\\CurrentControlSet\\Enum\\DISPLAY\\{model}\\{instance}\\Device Parameters"
    ))
}

/// 设备是不是实体硬件:看 PnP 设备路径的总线前缀。`ROOT\`(软件虚拟的)、`BTH\`(蓝牙个人局域网)、
/// `SWD\` 等都不算;PCI、USB、HD Audio 总线上的才算。
pub fn is_physical_device(pnp_id: &str) -> bool {
    let bus = pnp_id.split('\\').next().unwrap_or("").to_ascii_uppercase();
    [
        "PCI",
        "USB",
        "HDAUDIO",
        "INTELAUDIO",
        "ACPI",
        "SDIO",
        "PCMCIA",
    ]
    .contains(&bus.as_str())
}

/// 网卡速率(bit/s)转 Mbps;没连上时 Windows 会报一个巨大的占位数,过滤掉
pub fn link_speed_mbps(bps: u64) -> Option<u64> {
    (1..=1_000_000_000_000)
        .contains(&bps)
        .then_some(bps / 1_000_000)
}

/// 字节数转人读:按 1024 进位,如 `32 GB`、`8 GB`、`512 MB`。
pub fn format_binary(bytes: u64) -> String {
    format_bytes(bytes, 1024.0)
}

/// 硬盘容量按 1000 进位(和厂商标称一致),如 `2 TB`、`512 GB`。
pub fn format_decimal(bytes: u64) -> String {
    format_bytes(bytes, 1000.0)
}

/// 按给定进位基数(1024 / 1000)换算到合适的单位。
fn format_bytes(bytes: u64, base: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= base && i < UNITS.len() - 1 {
        v /= base;
        i += 1;
    }
    trim_number(v, UNITS[i])
}

/// 显存按标称容量显示:DXGI 给的专用显存会扣掉一点保留区(8 GB 的卡报 7.76 GB),
/// 1 GB 以上四舍五入到整 GB,免得验机的人以为卡是假的。
pub fn format_vram(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gib = bytes as f64 / GIB;
    if gib < 1.0 {
        return format_binary(bytes);
    }
    format!("{:.0} GB", gib.round())
}

fn trim_number(v: f64, unit: &str) -> String {
    // 三位数就不带小数(512.1 GB 显示成 512 GB)
    if v >= 100.0 || (v - v.round()).abs() < 0.05 {
        format!("{:.0} {unit}", v.round())
    } else {
        format!("{v:.1} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 清理占位符和多余空格() {
        assert_eq!(clean("  To be filled by O.E.M.  "), None);
        assert_eq!(clean("Default string"), None);
        assert_eq!(clean("SYSTEM PRODUCT NAME"), None);
        assert_eq!(clean(""), None);
        assert_eq!(clean("\0\0"), None);
        assert_eq!(
            clean("AMD Ryzen 9 9950X 16-Core Processor            "),
            Some("AMD Ryzen 9 9950X 16-Core Processor".into())
        );
        assert_eq!(
            clean("Intel(R)  Core(TM)   i7"),
            Some("Intel(R) Core(TM) i7".into())
        );
    }

    #[test]
    fn 内存类型映射() {
        // DDR5:MemoryType 常为 0,要看 SMBIOSMemoryType
        assert_eq!(memory_type(Some(34), Some(0)), Some("DDR5"));
        assert_eq!(memory_type(Some(26), Some(0)), Some("DDR4"));
        assert_eq!(memory_type(Some(35), None), Some("LPDDR5"));
        // SMBIOS 没给,退回老字段
        assert_eq!(memory_type(Some(0), Some(24)), Some("DDR3"));
        assert_eq!(memory_type(None, None), None);
        assert_eq!(memory_type(Some(2), Some(0)), None);
    }

    #[test]
    fn 内存厂商编码() {
        assert_eq!(memory_vendor("80CE"), Some("Samsung".into()));
        assert_eq!(memory_vendor("Corsair"), Some("Corsair".into()));
        assert_eq!(memory_vendor("Unknown"), None);
    }

    #[test]
    fn 通道推测() {
        let ddr4 = ["DDR4"];
        let a = vec!["P0 CHANNEL A".to_string(), "P0 CHANNEL B".to_string()];
        assert_eq!(guess_channels(&a, &ddr4), Some("双通道".into()));
        let b = vec![
            "Controller0-ChannelA-DIMM0".to_string(),
            "Controller0-ChannelA-DIMM1".to_string(),
        ];
        assert_eq!(guess_channels(&b, &ddr4), Some("单通道".into()));
        let c = vec!["BANK 0".to_string(), "BANK 2".to_string()];
        assert_eq!(guess_channels(&c, &ddr4), Some("双通道".into()));
        assert_eq!(
            guess_channels(&["DIMM 1".to_string()], &ddr4),
            Some("单通道".into())
        );
        assert_eq!(guess_channels(&[], &ddr4), None);
    }

    #[test]
    fn 通道推测_控制器加通道() {
        // Intel 12 代起:两个控制器各一个 A 通道 = 双通道
        let two = vec![
            "BANK 0 Controller0-ChannelA-DIMM1".to_string(),
            "BANK 0 Controller1-ChannelA-DIMM1".to_string(),
        ];
        assert_eq!(guess_channels(&two, &["DDR5"]), Some("双通道".into()));
        // 四条插满还是双通道
        let four = vec![
            "Controller0-ChannelA-DIMM0".to_string(),
            "Controller0-ChannelA-DIMM1".to_string(),
            "Controller1-ChannelA-DIMM0".to_string(),
            "Controller1-ChannelA-DIMM1".to_string(),
        ];
        assert_eq!(guess_channels(&four, &["DDR4"]), Some("双通道".into()));
        // 同一控制器的 A、B 两个通道
        let ab = vec![
            "Controller0-ChannelA".to_string(),
            "Controller0-ChannelB".to_string(),
        ];
        assert_eq!(guess_channels(&ab, &["DDR4"]), Some("双通道".into()));
    }

    #[test]
    fn 通道推测_板载_lpddr_不推测() {
        let labels = vec![
            "Controller0-ChannelA-DIMM0".to_string(),
            "Controller1-ChannelA-DIMM0".to_string(),
        ];
        assert_eq!(guess_channels(&labels, &["LPDDR5"]), None);
        assert_eq!(guess_channels(&labels, &["DDR5", "LPDDR4"]), None);
        // 类型读不到时照常推测
        assert_eq!(guess_channels(&labels, &[]), Some("双通道".into()));
    }

    #[test]
    fn wmi_日期() {
        assert_eq!(
            cim_date("20230915000000.000000+000"),
            Some("2023-09-15".into())
        );
        assert_eq!(cim_date("20261301000000.000000+000"), None);
        assert_eq!(cim_date("garbage"), None);
        assert_eq!(cim_date(""), None);
    }

    #[test]
    fn unix_时间转日期() {
        assert_eq!(unix_to_date(0), "1970-01-01");
        assert_eq!(unix_to_date(1_700_000_000), "2023-11-14");
        assert_eq!(unix_to_date(951_782_400), "2000-02-29");
    }

    #[test]
    fn unix_时间按本地时区转日期() {
        // 2023-11-14 22:13:20 UTC,东八区已是 11-15 06:13
        assert_eq!(unix_to_local_date(1_700_000_000, 8 * 3600), "2023-11-15");
        assert_eq!(unix_to_local_date(1_700_000_000, 0), "2023-11-14");
        // 西五区 2023-11-14 00:30 UTC → 前一天 19:30
        assert_eq!(unix_to_local_date(1_699_921_800, -5 * 3600), "2023-11-13");
        // 不会减成负数
        assert_eq!(unix_to_local_date(0, -3600), "1970-01-01");
    }

    #[test]
    fn 硬盘类型和接口() {
        assert_eq!(disk_media(Some(4), Some(17)), Some("SSD"));
        assert_eq!(disk_media(Some(3), Some(11)), Some("HDD"));
        assert_eq!(disk_media(Some(0), Some(17)), Some("SSD"));
        assert_eq!(disk_media(Some(0), Some(7)), None);
        assert_eq!(disk_bus(Some(17)), Some("NVMe"));
        assert_eq!(disk_bus(Some(11)), Some("SATA"));
        assert_eq!(disk_bus(Some(7)), Some("USB"));
        assert_eq!(disk_bus(Some(99)), None);
        assert_eq!(disk_health(Some(0)), Some("健康"));
        assert_eq!(disk_health(Some(5)), None);
    }

    #[test]
    fn 显卡() {
        assert_eq!(pci_vendor(0x10DE), Some("NVIDIA"));
        assert_eq!(pci_vendor(0x1234), None);
        assert_eq!(nvidia_driver_version("32.0.16.1742"), Some("617.42".into()));
        assert_eq!(nvidia_driver_version("31.0.15.5222"), Some("552.22".into()));
        assert_eq!(nvidia_driver_version("1.2.3"), None);
        assert!(!is_real_gpu("Microsoft Basic Render Driver", false));
        assert!(!is_real_gpu("Some GPU", true));
        assert!(is_real_gpu("NVIDIA GeForce RTX 4060 Ti", false));
        assert!(!is_real_gpu("Microsoft Basic Display Adapter", false));
        assert!(!is_real_gpu("Microsoft Remote Display Adapter", false));
        assert_eq!(
            pnp_vendor_id(r"PCI\VEN_10DE&DEV_2803&SUBSYS_51761458&REV_A1\4&1A2B3C&0&0008"),
            Some(0x10DE)
        );
        assert_eq!(pnp_vendor_id(r"pci\ven_8086&dev_a780"), Some(0x8086));
        assert_eq!(pnp_vendor_id(r"ROOT\DISPLAY\0000"), None);
        assert_eq!(pnp_vendor_id(r"PCI\VEN_1"), None);
    }

    #[test]
    fn 整机型号() {
        // 品牌机:型号和主板不一样
        assert_eq!(
            computer_model("ThinkPad X1 Carbon Gen 11", Some("21HMCTO1WW")),
            Some("ThinkPad X1 Carbon Gen 11".into())
        );
        // 技嘉:Model 就是主板型号
        assert_eq!(
            computer_model("B550 AORUS ELITE", Some("B550 AORUS ELITE")),
            None
        );
        // 微星:Model 是 MS-7C91,主板 Product 是 "MAG B550 TOMAHAWK (MS-7C91)"
        assert_eq!(
            computer_model("MS-7C91", Some("MAG B550 TOMAHAWK (MS-7C91)")),
            None
        );
        // 大小写不同也算
        assert_eq!(computer_model("b550m ds3h", Some("B550M DS3H AC")), None);
        // 华硕组装机的占位符
        assert_eq!(computer_model("All Series", Some("Z97-A")), None);
        // 主板型号太短不做子串比较
        assert_eq!(
            computer_model("HP ProDesk 600 G1", Some("600")),
            Some("HP ProDesk 600 G1".into())
        );
        // 主板读不到时照旧
        assert_eq!(computer_model("MS-7C91", None), Some("MS-7C91".into()));
        assert_eq!(computer_model("System Product Name", None), None);
    }

    #[test]
    fn 实体设备判断() {
        assert!(is_physical_device(
            r"PCI\VEN_10EC&DEV_8125&SUBSYS_88E11043&REV_0C\01000000684CE00000"
        ));
        assert!(is_physical_device(
            r"USB\VID_2D99&PID_A002&MI_01\A&1E59C2F2&0&0001"
        ));
        assert!(is_physical_device(r"HDAUDIO\FUNC_01&VEN_10EC&DEV_1168"));
        assert!(!is_physical_device(r"ROOT\VMS_MP\0000"));
        assert!(!is_physical_device(r"BTH\MS_BTHPAN\A&352EEB07&0&2"));
        assert!(!is_physical_device(r"ROOT\UNNAMED_DEVICE\0000"));
        assert_eq!(link_speed_mbps(1_000_000_000), Some(1000));
        assert_eq!(link_speed_mbps(9_223_372_036_854_775_807), None);
        assert_eq!(link_speed_mbps(0), None);
    }

    #[test]
    fn 系统名纠正() {
        assert_eq!(os_name("Windows 10 Pro", Some(26100)), "Windows 11 Pro");
        assert_eq!(os_name("Windows 10 Pro", Some(19045)), "Windows 10 Pro");
        assert_eq!(os_name("Windows 10 Home", None), "Windows 10 Home");
    }

    #[test]
    fn 电池损耗() {
        assert_eq!(battery_wear(50000, 40000), Some(20.0));
        assert_eq!(battery_wear(50000, 52000), Some(0.0));
        assert_eq!(battery_wear(0, 40000), None);
    }

    #[test]
    fn 缓存汇总() {
        // 两个核心各有 L1D/L1I/L2,共享一个 L3
        let raw: Vec<RawCache> = vec![
            (1, 2, 48 * 1024),
            (1, 1, 32 * 1024),
            (2, 0, 1024 * 1024),
            (1, 2, 48 * 1024),
            (1, 1, 32 * 1024),
            (2, 0, 1024 * 1024),
            (3, 0, 32 * 1024 * 1024),
        ];
        let c = aggregate_caches(&raw);
        assert_eq!(c.len(), 4);
        assert_eq!(
            (c[0].level, c[0].kind.as_str(), c[0].size_kb, c[0].count),
            (1, "数据", 48, 2)
        );
        assert_eq!((c[1].level, c[1].kind.as_str(), c[1].count), (1, "指令", 2));
        assert_eq!((c[2].level, c[2].size_kb, c[2].count), (2, 1024, 2));
        assert_eq!((c[3].level, c[3].size_kb, c[3].count), (3, 32768, 1));
    }

    /// 拼一个 27 寸、597×336 mm、型号 "LG ULTRAGEAR" 的 EDID 样例
    fn sample_edid() -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        // "GSM" = 7,19,13 → 0 00111 10011 01101
        e[8] = 0x1E;
        e[9] = 0x6D;
        e[21] = 60;
        e[22] = 34;
        // 第一个描述符:详细时序,像素时钟非零,尺寸 597×336 mm
        e[54] = 0x56;
        e[55] = 0x5E;
        e[66] = 0x55;
        e[67] = 0x50;
        e[68] = 0x21;
        // 第二个描述符:型号名
        e[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        let name = b"LG ULTRAGEAR\n";
        e[77..90].copy_from_slice(name);
        e
    }

    #[test]
    fn edid_解析() {
        let info = parse_edid(&sample_edid()).unwrap();
        assert_eq!(info.manufacturer.as_deref(), Some("GSM"));
        assert_eq!(info.name.as_deref(), Some("LG ULTRAGEAR"));
        assert_eq!(info.diagonal_inch, Some(27.0));
    }

    #[test]
    fn edid_没有详细时序时用厘米尺寸() {
        let mut e = sample_edid();
        e[54] = 0;
        e[55] = 0;
        let info = parse_edid(&e).unwrap();
        // 60×34 cm ≈ 27.2 寸
        assert_eq!(info.diagonal_inch, Some(27.2));
    }

    #[test]
    fn edid_没有型号描述符时用_0xfe_字符串() {
        let mut e = sample_edid();
        // 笔记本内屏:第二个描述符是厂商串,第三个是面板型号,没有 0xFC
        e[72..77].copy_from_slice(&[0, 0, 0, 0xFE, 0]);
        e[77..90].copy_from_slice(b"AUO\n         ");
        e[90..95].copy_from_slice(&[0, 0, 0, 0xFE, 0]);
        e[95..108].copy_from_slice(b"B140HAN04.0\n ");
        let info = parse_edid(&e).unwrap();
        assert_eq!(info.name.as_deref(), Some("B140HAN04.0"));

        // 0xFC 和 0xFE 都有时以 0xFC 为准
        let mut e = sample_edid();
        e[90..95].copy_from_slice(&[0, 0, 0, 0xFE, 0]);
        e[95..108].copy_from_slice(b"LM270WQ1\n    ");
        let info = parse_edid(&e).unwrap();
        assert_eq!(info.name.as_deref(), Some("LG ULTRAGEAR"));
    }

    #[test]
    fn edid_序列号() {
        // 样例里没填:基本块数字是 0,没有 0xFF 描述符
        assert_eq!(parse_edid(&sample_edid()).unwrap().serial, None);
        // 只有数字序列号
        let mut e = sample_edid();
        e[12..16].copy_from_slice(&123456u32.to_le_bytes());
        assert_eq!(parse_edid(&e).unwrap().serial.as_deref(), Some("123456"));
        // 占位值和太短的数字不算序列号
        for fake in [u32::MAX, 0x0101_0101, 1, 999] {
            let mut f = sample_edid();
            f[12..16].copy_from_slice(&fake.to_le_bytes());
            assert_eq!(parse_edid(&f).unwrap().serial, None, "{fake}");
        }
        // 0xFF 文本优先
        e[90..95].copy_from_slice(&[0, 0, 0, 0xFF, 0]);
        e[95..108].copy_from_slice(b"304NTQDAB123\n");
        assert_eq!(
            parse_edid(&e).unwrap().serial.as_deref(),
            Some("304NTQDAB123")
        );
    }

    #[test]
    fn edid_生产日期() {
        let mut e = sample_edid();
        // 样例年份字节是 0(1990 年):当成没写
        assert_eq!(parse_edid(&e).unwrap().manufactured, None);
        e[16] = 12;
        e[17] = 33;
        assert_eq!(
            parse_edid(&e).unwrap().manufactured.as_deref(),
            Some("2023 年第 12 周")
        );
        e[16] = 0;
        assert_eq!(
            parse_edid(&e).unwrap().manufactured.as_deref(),
            Some("2023 年")
        );
        // 0xFF:第 17 字节是型号年份,不是生产日期
        e[16] = 0xFF;
        assert_eq!(parse_edid(&e).unwrap().manufactured, None);
    }

    #[test]
    fn nvme_健康日志() {
        let mut log = vec![0u8; 512];
        log[1..3].copy_from_slice(&313u16.to_le_bytes()); // 40 °C
        log[5] = 3; // 寿命用掉 3%
        log[48..56].copy_from_slice(&20_000_000u64.to_le_bytes()); // 写入 20000000 单位 = 10.24 TB
        log[112..120].copy_from_slice(&456u64.to_le_bytes());
        log[128..136].copy_from_slice(&1234u64.to_le_bytes());
        let h = nvme_health(&log).unwrap();
        assert_eq!(h.life_left_percent, 97);
        assert_eq!(h.written_bytes, 10_240_000_000_000);
        assert_eq!(h.power_cycles, 456);
        assert_eq!(h.power_on_hours, 1234);
        // 寿命用超 100% 的老盘,剩余写 0 不写负数
        log[5] = 120;
        assert_eq!(nvme_health(&log).unwrap().life_left_percent, 0);
        // 计数高 8 字节不是 0:数据读坏了
        log[5] = 3;
        log[136] = 1;
        assert_eq!(nvme_health(&log), None);
        log[136] = 0;
        // 温度不像话:数据不对
        log[1..3].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(nvme_health(&log), None);
        assert_eq!(nvme_health(&[0u8; 10]), None);
    }

    #[test]
    fn 假序列号() {
        for fake in [
            "System Serial Number",
            "Default string",
            "To be filled by O.E.M.",
            "0000000000",
            "FFFFFFFF",
            "  ",
            "123",
            "Chassis Serial Number",
        ] {
            assert_eq!(serial(fake), None, "{fake}");
        }
        assert_eq!(
            serial(" S6B0NJ0W123456X ").as_deref(),
            Some("S6B0NJ0W123456X")
        );
        assert_eq!(serial("PF3ABCDE").as_deref(), Some("PF3ABCDE"));
        assert!(is_eui64("0025_3851_4150_1234."));
        assert!(is_eui64("0025_3851_4150_1234_0000_0000_0000_0001."));
        assert!(!is_eui64("S6B0NJ0W123456X"));
        assert!(!is_eui64("WD_BLACK"));
    }

    #[test]
    fn edid_头不对() {
        assert_eq!(parse_edid(&[0u8; 128]), None);
        assert_eq!(parse_edid(&[0u8; 10]), None);
    }

    #[test]
    fn 显示器注册表路径() {
        assert_eq!(
            monitor_registry_path(
                r"\\?\DISPLAY#GSM5B7F#5&2a1b3c&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
            ),
            Some(
                r"SYSTEM\CurrentControlSet\Enum\DISPLAY\GSM5B7F\5&2a1b3c&0&UID4352\Device Parameters"
                    .into()
            )
        );
        assert_eq!(monitor_registry_path("garbage"), None);
    }

    #[test]
    fn 容量格式() {
        assert_eq!(format_binary(34_359_738_368), "32 GB");
        assert_eq!(
            format_binary(8 * 1024 * 1024 * 1024 + 512 * 1024 * 1024),
            "8.5 GB"
        );
        assert_eq!(format_decimal(2_000_398_934_016), "2 TB");
        assert_eq!(format_decimal(512_110_190_592), "512 GB");
        assert_eq!(format_vram(8_335_130_624), "8 GB");
        assert_eq!(format_vram(12_557_746_176), "12 GB");
        assert_eq!(format_vram(512 * 1024 * 1024), "512 MB");
    }
}
