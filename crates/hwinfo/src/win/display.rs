//! 显示器:`EnumDisplayDevices` 找出接在桌面上的输出和显示器,`EnumDisplaySettings` 取当前分辨率
//! 和刷新率;型号名和尺寸从注册表里的 EDID 解析。

use super::{SectionResult, util};
use crate::{Display, parse};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW,
    ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows::core::{HSTRING, PCWSTR};

/// `EnumDisplayDevicesW` 的标志:返回设备接口路径(里面带注册表位置)
const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;

pub fn collect() -> SectionResult<Vec<Display>> {
    Ok(monitors().into_iter().map(|(d, _)| d).collect())
}

/// 接在桌面上的显示器,连同解析出的 EDID(序列号要用,见 serial.rs)。主显示器排第一
pub(super) fn monitors() -> Vec<(Display, Option<parse::EdidInfo>)> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut adapter = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut adapter, 0) }.as_bool() {
            break;
        }
        if !adapter
            .StateFlags
            .contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
        {
            continue;
        }
        let device_name = HSTRING::from(util::wide(&adapter.DeviceName));

        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let has_mode =
            unsafe { EnumDisplaySettingsW(&device_name, ENUM_CURRENT_SETTINGS, &mut mode) }
                .as_bool();

        let mut monitor = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let has_monitor = unsafe {
            EnumDisplayDevicesW(&device_name, 0, &mut monitor, EDD_GET_DEVICE_INTERFACE_NAME)
        }
        .as_bool();

        let edid = has_monitor
            .then(|| parse::monitor_registry_path(&util::wide(&monitor.DeviceID)))
            .flatten()
            .and_then(|path| util::reg_binary(&path, "EDID"))
            .and_then(|bytes| parse::parse_edid(&bytes));

        let fallback_name = has_monitor
            .then(|| parse::clean(&util::wide(&monitor.DeviceString)))
            .flatten();

        let display = Display {
            name: edid.as_ref().and_then(|e| e.name.clone()).or(fallback_name),
            manufacturer: edid.as_ref().and_then(|e| e.manufacturer.clone()),
            width: has_mode.then_some(mode.dmPelsWidth).filter(|&v| v > 0),
            height: has_mode.then_some(mode.dmPelsHeight).filter(|&v| v > 0),
            // 0 和 1 表示"硬件默认刷新率",不是真实值
            refresh_hz: has_mode
                .then_some(mode.dmDisplayFrequency)
                .filter(|&v| v > 1),
            diagonal_inch: edid.as_ref().and_then(|e| e.diagonal_inch),
            primary: adapter.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE),
            manufactured: edid.as_ref().and_then(|e| e.manufactured.clone()),
        };
        out.push((display, edid));
    }
    // 主显示器排第一
    out.sort_by_key(|(d, _)| !d.primary);
    out
}
