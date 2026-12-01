//! 硬盘:`ROOT\Microsoft\Windows\Storage` 的 `MSFT_PhysicalDisk`,再用 `MSFT_Partition`
//! 查出每块盘上有哪些盘符和各分区用了多少,温度走存储 IOCTL(见 sensors.rs)。序列号不在这里读(见 serial.rs)。

use super::device::Device;
use super::{SectionResult, nvme, sensors, util};
use crate::{Disk, PartitionSpace, parse};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PhysicalDisk {
    device_id: Option<String>,
    friendly_name: Option<String>,
    model: Option<String>,
    size: Option<u64>,
    media_type: Option<u16>,
    bus_type: Option<u16>,
    health_status: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Partition {
    disk_number: Option<u32>,
    // WMI 的 char16,wmi crate 转成单字符字符串;没盘符的分区是 NUL 字符
    drive_letter: Option<String>,
}

pub fn collect() -> SectionResult<Vec<Disk>> {
    let con = util::wmi("ROOT\\Microsoft\\Windows\\Storage")?;
    let rows: Vec<PhysicalDisk> = util::query(
        &con,
        "SELECT DeviceId, FriendlyName, Model, Size, MediaType, BusType, HealthStatus \
         FROM MSFT_PhysicalDisk",
    )?;
    // 盘符查不到只是少了这一栏
    let partitions: Vec<Partition> =
        util::query(&con, "SELECT DiskNumber, DriveLetter FROM MSFT_Partition").unwrap_or_default();

    let mut disks: Vec<(Option<u32>, Disk)> = rows
        .into_iter()
        .map(|r| {
            let number = r.device_id.as_deref().and_then(|d| d.trim().parse().ok());
            let mut letters: Vec<String> = partitions
                .iter()
                .filter(|p| number.is_some() && p.disk_number == number)
                .filter_map(|p| p.drive_letter.as_deref().and_then(|s| s.chars().next()))
                .filter(char::is_ascii_alphabetic)
                .map(|c| format!("{}:", c.to_ascii_uppercase()))
                .collect();
            letters.sort();
            let media = parse::disk_media(r.media_type, r.bus_type);
            // 温度和健康日志都要问盘,只开一次。只问固态盘:机械盘在休眠时被问会先转起来,
            // 要等好几秒,整个硬盘一项会拖过超时变成"读取超时",每次打开程序还把盘吵醒
            let device = number
                .filter(|_| media == Some("SSD"))
                .and_then(Device::physical_drive);
            let partitions = letters
                .iter()
                .filter_map(|l| {
                    let (free, total) = util::disk_space(Path::new(&format!("{l}\\")))?;
                    Some(PartitionSpace {
                        letter: l.clone(),
                        total_bytes: total,
                        free_bytes: free,
                    })
                })
                .collect();
            let disk = Disk {
                model: parse::clean_opt(r.friendly_name).or_else(|| parse::clean_opt(r.model)),
                size_bytes: r.size.filter(|&s| s > 0),
                media: media.map(Into::into),
                bus: parse::disk_bus(r.bus_type).map(Into::into),
                health: parse::disk_health(r.health_status).map(Into::into),
                letters,
                temperature_c: device
                    .as_ref()
                    .and_then(sensors::temperature_of)
                    .map(|t| t.celsius),
                partitions,
                health_detail: device.as_ref().and_then(nvme::health),
            };
            (number, disk)
        })
        .collect();
    // 按磁盘编号排,系统盘通常是 0 号
    disks.sort_by_key(|(n, _)| n.unwrap_or(u32::MAX));
    Ok(disks.into_iter().map(|(_, d)| d).collect())
}
