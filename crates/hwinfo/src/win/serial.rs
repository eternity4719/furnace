//! 序列号:整机 `Win32_BIOS`(品牌机的服务编号在这)、主板 `Win32_BaseBoard`、
//! 硬盘(NVMe 发 Identify 命令读,其余 `MSFT_PhysicalDisk`)、内存 `Win32_PhysicalMemory`、显示器 EDID。
//! 只在详情页点"显示序列号"时读,不进 `HardwareInfo`(见 `crate::Serials`)。

use super::device::Device;
use super::{SectionResult, memory, nvme, spawn, take, util};
use crate::{CollectError, NamedSerial, Serials, parse};
use serde::Deserialize;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SerialOnly {
    serial_number: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DiskRow {
    device_id: Option<String>,
    friendly_name: Option<String>,
    model: Option<String>,
    serial_number: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MemoryRow {
    device_locator: Option<String>,
    bank_label: Option<String>,
    serial_number: Option<String>,
}

pub fn collect() -> Serials {
    let deadline = Instant::now() + TIMEOUT;
    let mut errors: Vec<CollectError> = Vec::new();
    let computer = spawn(computer);
    let board = spawn(motherboard);
    let disks = spawn(disks);
    let memory = spawn(memory_modules);
    let displays = spawn(displays);
    Serials {
        computer: take("整机", computer, deadline, &mut errors).flatten(),
        motherboard: take("主板", board, deadline, &mut errors).flatten(),
        disks: take("硬盘", disks, deadline, &mut errors).unwrap_or_default(),
        memory: take("内存", memory, deadline, &mut errors).unwrap_or_default(),
        displays: take("显示器", displays, deadline, &mut errors).unwrap_or_default(),
        errors,
    }
}

/// 第一行的序列号(这几张表正常只有一行)
fn first_serial(class: &str) -> SectionResult<Option<String>> {
    let con = util::wmi("ROOT\\CIMV2")?;
    let rows: Vec<SerialOnly> = util::query(&con, &format!("SELECT SerialNumber FROM {class}"))?;
    Ok(rows
        .into_iter()
        .find_map(|r| parse::serial_opt(r.serial_number)))
}

fn computer() -> SectionResult<Option<String>> {
    // 品牌机的服务编号(戴尔 Service Tag、联想主机编号)在 BIOS 里;没有再看机箱
    match first_serial("Win32_BIOS")? {
        Some(s) => Ok(Some(s)),
        None => first_serial("Win32_SystemEnclosure"),
    }
}

fn motherboard() -> SectionResult<Option<String>> {
    first_serial("Win32_BaseBoard")
}

fn disks() -> SectionResult<Vec<NamedSerial>> {
    let con = util::wmi("ROOT\\Microsoft\\Windows\\Storage")?;
    let rows: Vec<DiskRow> = util::query(
        &con,
        "SELECT DeviceId, FriendlyName, Model, SerialNumber FROM MSFT_PhysicalDisk",
    )?;
    // 和配置详情一样按磁盘编号排
    let mut list: Vec<(u32, NamedSerial)> = rows
        .into_iter()
        .map(|r| {
            let number = r.device_id.as_deref().and_then(|d| d.trim().parse().ok());
            // NVMe 盘在 WMI 里给的是 EUI-64 编号(`0025_38xx_xxxx_xxxx.`),不是标签上印的序列号,
            // 要直接问盘;问不到也不拿 EUI-64 充数
            let wmi = parse::serial_opt(r.serial_number).filter(|s| !parse::is_eui64(s));
            let item = NamedSerial {
                name: parse::clean_opt(r.friendly_name).or_else(|| parse::clean_opt(r.model)),
                serial: number
                    .and_then(Device::physical_drive)
                    .as_ref()
                    .and_then(nvme::serial)
                    .or(wmi),
            };
            (number.unwrap_or(u32::MAX), item)
        })
        .collect();
    list.sort_by_key(|(n, _)| *n);
    Ok(list.into_iter().map(|(_, d)| d).collect())
}

fn memory_modules() -> SectionResult<Vec<NamedSerial>> {
    let con = util::wmi("ROOT\\CIMV2")?;
    let rows: Vec<MemoryRow> = util::query(
        &con,
        "SELECT DeviceLocator, BankLabel, SerialNumber FROM Win32_PhysicalMemory",
    )?;
    Ok(rows
        .into_iter()
        .map(|r| NamedSerial {
            name: memory::slot_name(
                parse::clean_opt(r.bank_label),
                parse::clean_opt(r.device_locator),
            ),
            serial: parse::serial_opt(r.serial_number),
        })
        .collect())
}

fn displays() -> SectionResult<Vec<NamedSerial>> {
    Ok(super::display::monitors()
        .into_iter()
        .map(|(d, edid)| NamedSerial {
            name: d.name,
            serial: edid.and_then(|e| e.serial),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    /// 本机读一遍,只打前 3 位(cargo test -p hwinfo 本机序列号 -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn 本机序列号() {
        let mask = |s: &Option<String>| {
            s.as_ref().map(|v| {
                let head: String = v.chars().take(3).collect();
                format!("{head}…({} 位)", v.chars().count())
            })
        };
        let s = super::collect();
        println!(
            "整机 {:?} 主板 {:?}",
            mask(&s.computer),
            mask(&s.motherboard)
        );
        for (kind, list) in [
            ("硬盘", &s.disks),
            ("内存", &s.memory),
            ("显示器", &s.displays),
        ] {
            for d in list {
                println!("{kind} {:?}:{:?}", d.name, mask(&d.serial));
            }
        }
        println!("错误 {:?}", s.errors);
    }
}
