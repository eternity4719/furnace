//! 存储设备句柄:只为查属性打开,不要读写权限(普通用户也能开),出作用域自动关。
//! 读温度、读 NVMe 健康日志和序列号、查盘符在哪块盘上都用它,一块盘查几样只开一次。

use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::HSTRING;

pub struct Device(HANDLE);

impl Device {
    /// 打开 `\\.\PhysicalDrive3`、`\\.\C:` 这类设备路径
    pub fn open(path: &str) -> Option<Self> {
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
        .map(Self)
    }

    /// 第 `number` 块物理硬盘,和 `MSFT_PhysicalDisk.DeviceId` 是同一个编号
    pub fn physical_drive(number: u32) -> Option<Self> {
        Self::open(&format!(r"\\.\PhysicalDrive{number}"))
    }

    /// 发一个 IOCTL,返回写回了多少字节;失败返回 None。
    ///
    /// # Safety
    /// `input`、`output` 必须指向至少给定长度、在调用期间有效的内存(可以是同一块)。
    pub unsafe fn ioctl(
        &self,
        code: u32,
        input: Option<(*const c_void, u32)>,
        output: (*mut c_void, u32),
    ) -> Option<u32> {
        let mut returned = 0u32;
        let (in_ptr, in_len) = input.map_or((None, 0), |(p, n)| (Some(p), n));
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                in_ptr,
                in_len,
                Some(output.0),
                output.1,
                Some(&mut returned),
                None,
            )
        }
        .ok()
        .map(|_| returned)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
