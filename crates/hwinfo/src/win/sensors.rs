//! 不用驱动、不用管理员能读的传感器:
//! - 显卡温度:`D3DKMTQueryAdapterInfo(KMTQAITYPE_ADAPTERPERFDATA)`,任务管理器"性能"页的显卡温度就是它,
//!   WDDM 2.4 起的独显基本都有,核显多半报 0(当作读不到)
//! - 硬盘温度:`IOCTL_STORAGE_QUERY_PROPERTY` 查 `StorageDeviceTemperatureProperty`,设备句柄不要读写权限
//! - 处理器实际频率:性能计数器 `Processor Information(_Total)\% Processor Performance`,
//!   相对基础频率的百分比,睿频时超过 100

use crate::sensors::GpuTemp;
use std::mem::size_of;
use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERPERFDATA,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    StorageDeviceTemperatureProperty,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::{HSTRING, w};

/// 一块显卡的核心温度(°C);读不到或驱动报 0 返回 None
pub fn gpu_temperature(luid: LUID) -> Option<f32> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: luid,
        hAdapter: 0,
    };
    if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.is_err() {
        return None;
    }
    let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: open.hAdapter,
        Type: KMTQAITYPE_ADAPTERPERFDATA,
        pPrivateDriverData: (&raw mut perf).cast(),
        PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
    };
    let status = unsafe { D3DKMTQueryAdapterInfo(&mut query) };
    unsafe {
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
    }
    // 单位是 0.1 °C
    let c = perf.Temperature as f32 / 10.0;
    (status.is_ok() && c > 0.0 && c < 150.0).then_some(c)
}

/// 所有真显卡的温度(读不到温度的不列)
pub fn gpu_temperatures() -> Vec<GpuTemp> {
    let mut out: Vec<GpuTemp> = Vec::new();
    for (name, desc) in super::gpu::real_adapters().unwrap_or_default() {
        let Some(name) = name else {
            continue;
        };
        // 虚拟显示器会让同一块卡换个 LUID 再出现一次,同名同温度的只留一条
        if let Some(celsius) = gpu_temperature(desc.AdapterLuid)
            && !out.iter().any(|g| g.name == name && g.celsius == celsius)
        {
            out.push(GpuTemp { name, celsius });
        }
    }
    out
}

/// 打开设备只为查属性,不要读写权限(普通用户也能开)
pub(super) fn open_device(path: &str) -> Option<HANDLE> {
    unsafe {
        CreateFileW(
            &HSTRING::from(path),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()
}

/// 第 `number` 块物理硬盘的温度(°C),和 `MSFT_PhysicalDisk.DeviceId` 是同一个编号
pub fn disk_temperature(number: u32) -> Option<f32> {
    let handle = open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceTemperatureProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // 按 8 字节对齐收,描述符后面跟着若干个温度传感器
    let mut buf = [0u64; 64];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(buf.as_mut_ptr().cast()),
            size_of_val(&buf) as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok.is_err() || (returned as usize) < size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
        return None;
    }
    let desc = unsafe { &*buf.as_ptr().cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() };
    if desc.InfoCount == 0 {
        return None;
    }
    // 第一个是整盘的综合温度(NVMe 的 Composite)
    let c = desc.TemperatureInfo[0].Temperature as f32;
    (c > 0.0 && c < 150.0).then_some(c)
}

/// 盘符(如 `C`)所在的物理硬盘编号
pub fn disk_number_of(letter: char) -> Option<u32> {
    let handle = open_device(&format!(r"\\.\{}:", letter.to_ascii_uppercase()))?;
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut number).cast()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    ok.ok().map(|_| number.DeviceNumber)
}

/// 处理器实际频率(相对基础频率的百分比)。性能计数器是两次采样的差值,
/// 所以第一次 [`CpuClock::percent`] 是从 [`CpuClock::open`] 算起的平均
pub struct CpuClock {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl CpuClock {
    pub fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(None, 0, &mut query) } != 0 {
            return None;
        }
        // 先包起来:后面失败提前返回时由 Drop 关掉查询
        let mut clock = Self {
            query,
            counter: PDH_HCOUNTER::default(),
        };
        // 英文计数器名,中文系统上一样能用
        let path = w!(r"\Processor Information(_Total)\% Processor Performance");
        if unsafe { PdhAddEnglishCounterW(clock.query, path, 0, &mut clock.counter) } != 0
            || unsafe { PdhCollectQueryData(clock.query) } != 0
        {
            return None;
        }
        Some(clock)
    }

    pub fn percent(&mut self) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let mut value = PDH_FMT_COUNTERVALUE::default();
        if unsafe { PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, None, &mut value) }
            != 0
        {
            return None;
        }
        let v = unsafe { value.Anonymous.doubleValue };
        (v.is_finite() && v > 0.0).then_some(v)
    }
}

impl Drop for CpuClock {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
