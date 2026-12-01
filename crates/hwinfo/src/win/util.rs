//! 注册表、宽字符、WMI 连接等公用小件。

use std::path::Path;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::HSTRING;
use wmi::WMIConnection;

/// 某个目录所在分区的(剩余, 总共)字节数
pub fn disk_space(dir: &Path) -> Option<(u64, u64)> {
    let mut free = 0u64;
    let mut total = 0u64;
    let path = HSTRING::from(dir.as_os_str());
    unsafe { GetDiskFreeSpaceExW(&path, Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((free, total))
}

/// 打开某个命名空间的 WMI 连接,错误转成中文说明。
pub fn wmi(namespace: &str) -> Result<WMIConnection, String> {
    WMIConnection::with_namespace_path(namespace)
        .map_err(|e| format!("连接 WMI {namespace} 失败:{e}"))
}

/// WMI 查询,错误转成中文说明。
pub fn query<T: serde::de::DeserializeOwned>(
    con: &WMIConnection,
    wql: &str,
) -> Result<Vec<T>, String> {
    con.raw_query(wql)
        .map_err(|e| format!("WMI 查询失败({wql}):{e}"))
}

/// 以 0 结尾的 UTF-16 数组转字符串。
pub fn wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn reg_raw(hkey: HKEY, subkey: &str, value: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let subkey = HSTRING::from(subkey);
    let value = HSTRING::from(value);
    let mut len: u32 = 0;
    // 先问长度,再取数据
    let status = unsafe { RegGetValueW(hkey, &subkey, &value, flags, None, None, Some(&mut len)) };
    if status != ERROR_SUCCESS || len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    let status = unsafe {
        RegGetValueW(
            hkey,
            &subkey,
            &value,
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(len as usize);
    Some(buf)
}

/// 读 HKLM 下的字符串值。
pub fn reg_string(subkey: &str, value: &str) -> Option<String> {
    let bytes = reg_raw(HKEY_LOCAL_MACHINE, subkey, value, RRF_RT_REG_SZ)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(wide(&units))
}

/// 读 HKLM 下的 DWORD 值。
pub fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let bytes = reg_raw(HKEY_LOCAL_MACHINE, subkey, value, RRF_RT_REG_DWORD)?;
    Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
}

/// 读 HKLM 下的二进制值。
pub fn reg_binary(subkey: &str, value: &str) -> Option<Vec<u8>> {
    reg_raw(HKEY_LOCAL_MACHINE, subkey, value, RRF_RT_REG_BINARY)
}

/// 当前本地时间,`YYYY-MM-DD HH:MM:SS`。
pub fn local_time_text() -> String {
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
