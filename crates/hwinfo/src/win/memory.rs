//! 内存:`Win32_PhysicalMemory`。DDR5 的 `MemoryType` 常为 0,类型看 `SMBIOSMemoryType`;
//! 当前运行速率用 `ConfiguredClockSpeed`。只选需要的列;序列号不在这里读(见 serial.rs)。

use super::{SectionResult, util};
use crate::{Memory, MemoryModule, parse};
use serde::Deserialize;
use windows::Win32::System::SystemInformation::GetPhysicallyInstalledSystemMemory;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PhysicalMemory {
    device_locator: Option<String>,
    bank_label: Option<String>,
    capacity: Option<u64>,
    memory_type: Option<u32>,
    #[serde(rename = "SMBIOSMemoryType")]
    smbios_memory_type: Option<u32>,
    speed: Option<u32>,
    configured_clock_speed: Option<u32>,
    manufacturer: Option<String>,
    part_number: Option<String>,
}

/// 插槽名:`BankLabel / DeviceLocator`,只有一个就用那一个(序列号页按同样的名字列)
pub(super) fn slot_name(bank: Option<String>, locator: Option<String>) -> Option<String> {
    match (bank, locator) {
        (Some(b), Some(l)) => Some(format!("{b} / {l}")),
        (b, l) => b.or(l),
    }
}

pub fn collect() -> SectionResult<Memory> {
    let rows: Vec<PhysicalMemory> = util::wmi("ROOT\\CIMV2").and_then(|con| {
        util::query(
            &con,
            "SELECT DeviceLocator, BankLabel, Capacity, MemoryType, SMBIOSMemoryType, Speed, \
             ConfiguredClockSpeed, Manufacturer, PartNumber FROM Win32_PhysicalMemory",
        )
    })?;

    let mut labels = Vec::new();
    let modules: Vec<MemoryModule> = rows
        .into_iter()
        .map(|r| {
            let locator = parse::clean_opt(r.device_locator);
            let bank = parse::clean_opt(r.bank_label);
            labels.push(format!(
                "{} {}",
                bank.as_deref().unwrap_or(""),
                locator.as_deref().unwrap_or("")
            ));
            MemoryModule {
                slot: slot_name(bank, locator),
                capacity_bytes: r.capacity.filter(|&c| c > 0),
                kind: parse::memory_type(r.smbios_memory_type, r.memory_type).map(Into::into),
                rated_mts: r.speed.filter(|&v| v > 0),
                configured_mts: r.configured_clock_speed.filter(|&v| v > 0),
                manufacturer: r.manufacturer.as_deref().and_then(parse::memory_vendor),
                part_number: parse::clean_opt(r.part_number),
            }
        })
        .collect();

    let summed: u64 = modules.iter().filter_map(|m| m.capacity_bytes).sum();
    let total_bytes = if summed > 0 {
        Some(summed)
    } else {
        // WMI 没给容量时退回系统接口(单位 KB)
        let mut kb = 0u64;
        unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }
            .ok()
            .map(|_| kb * 1024)
            .filter(|&b| b > 0)
    };

    let kinds: Vec<&str> = modules.iter().filter_map(|m| m.kind.as_deref()).collect();
    let channels = parse::guess_channels(&labels, &kinds);
    Ok(Memory {
        total_bytes,
        channels,
        modules,
    })
}
