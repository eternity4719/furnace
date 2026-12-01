//! 直接问 NVMe 盘:`IOCTL_STORAGE_QUERY_PROPERTY` 的协议专用查询,设备句柄不要读写权限,
//! 普通用户也能用(SATA 盘要 ATA 直通,得管理员,不做)。
//! - Identify Controller:序列号(WMI 给 NVMe 盘的是 EUI-64,不是标签上那串)
//! - 健康日志(SMART / Health Information,日志页 02h):通电时间、写入量、剩余寿命

use super::sensors;
use crate::{DiskHealth, parse};
use std::mem::size_of;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeIdentify, NVMeDataTypeLogPage, PropertyStandardQuery,
    ProtocolTypeNvme, STORAGE_PROPERTY_ID, STORAGE_PROTOCOL_NVME_DATA_TYPE,
    STORAGE_PROTOCOL_SPECIFIC_DATA, STORAGE_QUERY_TYPE, StorageAdapterProtocolSpecificProperty,
    StorageDeviceProtocolSpecificProperty,
};

/// 查询/返回共用的缓冲区:前 8 字节是 STORAGE_PROPERTY_QUERY 的头(返回时是
/// STORAGE_PROTOCOL_DATA_DESCRIPTOR 的 Version/Size),接着协议参数,再接数据
#[repr(C)]
struct ProtocolBuffer {
    property_id: STORAGE_PROPERTY_ID,
    query_type: STORAGE_QUERY_TYPE,
    spec: STORAGE_PROTOCOL_SPECIFIC_DATA,
    data: [u8; 4096],
}

/// 发一次协议专用查询,返回 `len` 字节数据;不是 NVMe 盘、驱动不支持都返回 None
fn query(
    number: u32,
    property: STORAGE_PROPERTY_ID,
    data_type: STORAGE_PROTOCOL_NVME_DATA_TYPE,
    request: u32,
    len: usize,
) -> Option<Vec<u8>> {
    let handle = sensors::open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
    let header = size_of::<ProtocolBuffer>() - 4096;
    let mut buf = Box::new(ProtocolBuffer {
        property_id: property,
        query_type: PropertyStandardQuery,
        spec: STORAGE_PROTOCOL_SPECIFIC_DATA {
            ProtocolType: ProtocolTypeNvme,
            DataType: data_type.0 as u32,
            ProtocolDataRequestValue: request,
            ProtocolDataOffset: size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32,
            ProtocolDataLength: len as u32,
            ..Default::default()
        },
        data: [0; 4096],
    });
    let size = (header + len) as u32;
    let ptr: *mut ProtocolBuffer = &mut *buf;
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(ptr.cast()),
            size,
            Some(ptr.cast()),
            size,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    // 返回的数据从协议参数开头往后 ProtocolDataOffset 字节处开始,正常就是 data
    let in_place =
        buf.spec.ProtocolDataOffset as usize == size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
    if ok.is_err() || (returned as usize) < header + len || !in_place {
        return None;
    }
    Some(buf.data[..len].to_vec())
}

/// Identify Controller(CNS = 1)第 4~23 字节的序列号。
/// 控制器信息要按"适配器"查;按"设备"查拿回来的是命名空间信息(开头是扇区数)
pub fn serial(number: u32) -> Option<String> {
    let data = query(
        number,
        StorageAdapterProtocolSpecificProperty,
        NVMeDataTypeIdentify,
        1,
        4096,
    )?;
    let sn: String = data[4..24].iter().map(|&b| b as char).collect();
    parse::serial(&sn)
}

/// 健康日志(日志页 02h,512 字节)。解析时拿复合温度核对一遍,数据对不上就当读不到
pub fn health(number: u32) -> Option<DiskHealth> {
    [
        StorageDeviceProtocolSpecificProperty,
        StorageAdapterProtocolSpecificProperty,
    ]
    .into_iter()
    .find_map(|p| query(number, p, NVMeDataTypeLogPage, 2, 512))
    .and_then(|log| parse::nvme_health(&log))
}
