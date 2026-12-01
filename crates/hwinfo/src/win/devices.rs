//! 整机型号、网卡、声卡。都走 WMI,不采集 MAC 地址;序列号不在这里读(见 serial.rs)。

use super::{SectionResult, util};
use crate::{AudioDevice, Computer, NetAdapter, parse};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ComputerSystem {
    manufacturer: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BaseBoard {
    product: Option<String>,
}

/// 组装机的型号是 "System Product Name" 之类的占位符,或者干脆填的主板型号,这时整项为 None
pub fn collect_computer() -> SectionResult<Option<Computer>> {
    let con = util::wmi("ROOT\\CIMV2")?;
    let rows: Vec<ComputerSystem> =
        util::query(&con, "SELECT Manufacturer, Model FROM Win32_ComputerSystem")?;
    // 主板型号读不到就不做比较
    let board = util::query::<BaseBoard>(&con, "SELECT Product FROM Win32_BaseBoard")
        .ok()
        .and_then(|rows| rows.into_iter().next())
        .and_then(|b| b.product);
    Ok(rows.into_iter().next().and_then(|r| {
        let model = parse::computer_model(r.model.as_deref()?, board.as_deref())?;
        Some(Computer {
            manufacturer: parse::clean_opt(r.manufacturer),
            model: Some(model),
        })
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct NetworkAdapter {
    name: Option<String>,
    #[serde(rename = "PNPDeviceID")]
    pnp_device_id: Option<String>,
    net_enabled: Option<bool>,
    net_connection_status: Option<u16>,
    speed: Option<u64>,
}

pub fn collect_network() -> SectionResult<Vec<NetAdapter>> {
    let con = util::wmi("ROOT\\CIMV2")?;
    let rows: Vec<NetworkAdapter> = util::query(
        &con,
        "SELECT Name, PNPDeviceID, NetEnabled, NetConnectionStatus, Speed \
         FROM Win32_NetworkAdapter WHERE PhysicalAdapter = TRUE",
    )?;
    Ok(rows
        .into_iter()
        .filter(|r| {
            r.pnp_device_id
                .as_deref()
                .is_some_and(parse::is_physical_device)
        })
        .map(|r| {
            // NetConnectionStatus 2 = 已连接
            let connected = r.net_enabled == Some(true) && r.net_connection_status == Some(2);
            NetAdapter {
                name: parse::clean_opt(r.name),
                connected,
                speed_mbps: r
                    .speed
                    .filter(|_| connected)
                    .and_then(parse::link_speed_mbps),
            }
        })
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SoundDevice {
    name: Option<String>,
    #[serde(rename = "PNPDeviceID")]
    pnp_device_id: Option<String>,
}

pub fn collect_audio() -> SectionResult<Vec<AudioDevice>> {
    let con = util::wmi("ROOT\\CIMV2")?;
    let rows: Vec<SoundDevice> =
        util::query(&con, "SELECT Name, PNPDeviceID FROM Win32_SoundDevice")?;
    Ok(rows
        .into_iter()
        .filter(|r| {
            r.pnp_device_id
                .as_deref()
                .is_some_and(parse::is_physical_device)
        })
        .map(|r| AudioDevice {
            name: parse::clean_opt(r.name),
        })
        .collect())
}
