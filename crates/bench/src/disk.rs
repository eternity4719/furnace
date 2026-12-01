//! 硬盘跑分。
//!
//! - 顺序读写:1 MiB 块,单线程单队列
//! - 随机 4K 读写:4 KiB 块,单线程,和 8 线程各一组
//!
//! 测试文件用 `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH` 打开,缓冲区按 4096 对齐,
//! 测的是盘不是系统缓存。文件还带 `FILE_FLAG_DELETE_ON_CLOSE`:正常结束、取消、出错、
//! 甚至进程被强行结束,系统关句柄时都会把它删掉。

use crate::runner::{Reporter, SubSpec};
use crate::{BenchOptions, CancelToken, CategoryResult, Timing};
use serde::Serialize;

pub const SUBTESTS: [SubSpec; 6] = [
    SubSpec {
        id: "disk.seq.read",
        name: "顺序读取",
        unit: "MB/s",
        lower_is_better: false,
    },
    SubSpec {
        id: "disk.seq.write",
        name: "顺序写入",
        unit: "MB/s",
        lower_is_better: false,
    },
    SubSpec {
        id: "disk.rnd4k.read",
        name: "4K 随机读取(单线程)",
        unit: "IOPS",
        lower_is_better: false,
    },
    SubSpec {
        id: "disk.rnd4k.write",
        name: "4K 随机写入(单线程)",
        unit: "IOPS",
        lower_is_better: false,
    },
    SubSpec {
        id: "disk.rnd4k.read.t8",
        name: "4K 随机读取(8 线程)",
        unit: "IOPS",
        lower_is_better: false,
    },
    SubSpec {
        id: "disk.rnd4k.write.t8",
        name: "4K 随机写入(8 线程)",
        unit: "IOPS",
        lower_is_better: false,
    },
];

/// 可以拿来测试的分区
#[derive(Serialize, Clone, Debug)]
pub struct Volume {
    /// 盘符根目录,如 `C:\`
    pub root: String,
    pub label: Option<String>,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub is_system: bool,
}

#[cfg(windows)]
pub use imp::{list_volumes, run, test_drive};

#[cfg(not(windows))]
pub fn list_volumes() -> Vec<Volume> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn test_drive(_opts: &BenchOptions) -> Option<char> {
    None
}

#[cfg(not(windows))]
pub fn run(
    _opts: &BenchOptions,
    _timing: Timing,
    _cancel: &CancelToken,
    _rep: &mut Reporter<'_>,
) -> Result<CategoryResult, crate::Cancelled> {
    Ok(CategoryResult::skipped(
        crate::Category::Disk,
        "当前只支持 Windows",
    ))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::Category;
    use crate::cpu::XorShift;
    use crate::runner::{self, Abort, measure, parallel_rate, run_until};
    use std::alloc::{Layout, alloc_zeroed, dealloc};
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CREATE_ALWAYS, CreateFileW, FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_NO_BUFFERING,
        FILE_FLAG_WRITE_THROUGH, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING,
        ReadFile, WriteFile,
    };
    use windows::Win32::System::IO::OVERLAPPED;
    use windows::core::HSTRING;

    /// 系统的 `DRIVE_FIXED`
    const DRIVE_FIXED: u32 = 3;
    const SEQ_BLOCK: usize = 1024 * 1024;
    const RND_BLOCK: usize = 4096;
    const ALIGN: usize = 4096;
    const THREADS: usize = 8;
    /// 剩余空间至少要比测试文件多这么多
    const MARGIN: u64 = 256 * 1024 * 1024;
    /// 测试文件名前缀,启动时顺手清掉上次异常残留
    const FILE_PREFIX: &str = "furnace-bench-";
    /// 选了非系统盘的根目录时,测试文件放在这个子目录里
    const DIR_NAME: &str = ".furnace-bench";
    /// 准备测试文件(写满)算在第一个子项里,占它这么多进度
    const PREP_SHARE: f64 = 0.2;

    pub fn list_volumes() -> Vec<Volume> {
        let system = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into())
            .to_ascii_uppercase();
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let root_h = HSTRING::from(root.as_str());
            if unsafe { GetDriveTypeW(&root_h) } != DRIVE_FIXED {
                continue;
            }
            let Some((free, total)) = hwinfo::disk_space(Path::new(&root)) else {
                continue;
            };
            let mut label = [0u16; 261];
            let label =
                unsafe { GetVolumeInformationW(&root_h, Some(&mut label), None, None, None, None) }
                    .ok()
                    .map(|_| wide(&label))
                    .filter(|s| !s.trim().is_empty());
            out.push(Volume {
                is_system: root.starts_with(&system),
                root,
                label,
                free_bytes: free,
                total_bytes: total,
            });
        }
        out
    }

    fn wide(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    /// 实际放测试文件的地方
    struct Location {
        dir: PathBuf,
        /// `.furnace-bench` 是我们专用的目录,不管是不是这次建的,测完都删
        /// (只有空目录才删得掉;上次被强行结束留下的空目录也会这样被清掉)
        remove_dir: bool,
        /// 写进结果的说明。临时目录的完整路径里有用户名,会进历史记录和分享截图,不能原样写
        label: String,
    }

    /// 硬盘跑分实际写在哪个盘(和测试时用的是同一套判断:没选时是临时目录所在的盘)。
    /// 监测温度、结果里写"测的是哪块硬盘"都用它,不另猜
    pub fn test_drive(opts: &BenchOptions) -> Option<char> {
        let loc = resolve_dir(
            opts.disk_dir.as_deref(),
            system_drive(),
            &std::env::temp_dir(),
        );
        drive_letter(&loc.dir)
    }

    fn system_drive() -> char {
        std::env::var("SystemDrive")
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('C')
            .to_ascii_uppercase()
    }

    /// 路径开头的盘符(`D:\xx` → `D`);UNC 之类的没有盘符
    fn drive_letter(p: &Path) -> Option<char> {
        let s = p.to_string_lossy();
        let mut chars = s.chars();
        let letter = chars.next()?.to_ascii_uppercase();
        (letter.is_ascii_alphabetic() && chars.next() == Some(':')).then_some(letter)
    }

    /// 把用户的选择换成实际放测试文件的目录:
    /// - 没选,或选的是系统盘根目录:系统临时目录(系统盘根目录一般不让普通用户写文件);
    ///   临时目录被改到了别的盘时,系统盘根目录照旧用盘根下的 `.furnace-bench`,不悄悄换盘
    /// - 其他盘的根目录:盘根下的 `.furnace-bench`,测完连目录一起删
    /// - 其他目录:就用这个目录
    fn resolve_dir(choice: Option<&Path>, system: char, temp: &Path) -> Location {
        let in_temp = || Location {
            dir: temp.to_path_buf(),
            remove_dir: false,
            label: match drive_letter(temp) {
                Some(l) if l == system => format!("系统盘({l}:)临时目录"),
                Some(l) => format!("{l}: 盘临时目录"),
                None => "系统临时目录".into(),
            },
        };
        let Some(choice) = choice else {
            return in_temp();
        };
        let root = if choice.parent().is_none() {
            drive_letter(choice)
        } else {
            None
        };
        match root {
            Some(l) if l == system && drive_letter(temp) == Some(system) => in_temp(),
            Some(l) => Location {
                dir: PathBuf::from(format!("{l}:\\")).join(DIR_NAME),
                remove_dir: true,
                label: format!("{l}:"),
            },
            None => Location {
                dir: choice.to_path_buf(),
                remove_dir: false,
                label: choice.display().to_string(),
            },
        }
    }

    /// 测试文件的守卫:不管怎么离开(正常、取消、出错、panic),drop 时关句柄、删文件、删自己建的目录。
    struct TestFile {
        handle: HANDLE,
        path: PathBuf,
        dir: PathBuf,
        remove_dir: bool,
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
            let _ = std::fs::remove_file(&self.path);
            if self.remove_dir {
                let _ = std::fs::remove_dir(&self.dir);
            }
        }
    }

    fn flags(delete_on_close: bool) -> FILE_FLAGS_AND_ATTRIBUTES {
        let mut f = FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH;
        if delete_on_close {
            f |= FILE_FLAG_DELETE_ON_CLOSE;
        }
        f
    }

    fn open(path: &Path, create: bool) -> windows::core::Result<HANDLE> {
        let name = HSTRING::from(path.as_os_str());
        unsafe {
            CreateFileW(
                &name,
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                if create { CREATE_ALWAYS } else { OPEN_EXISTING },
                flags(create),
                None,
            )
        }
    }

    /// 按 4096 对齐的缓冲区(无缓冲 IO 要求地址和长度都按扇区对齐)
    struct AlignedBuf {
        ptr: *mut u8,
        len: usize,
    }

    impl AlignedBuf {
        fn new(len: usize, seed: u64) -> Option<Self> {
            let layout = Layout::from_size_align(len, ALIGN).ok()?;
            let ptr = unsafe { alloc_zeroed(layout) };
            if ptr.is_null() {
                return None;
            }
            let mut b = Self { ptr, len };
            // 填随机数据,免得有的固态盘主控压缩/去重零数据,测出虚高的写入速度
            let mut rng = XorShift(seed | 1);
            for chunk in b.as_mut().chunks_mut(8) {
                let v = rng.next().to_le_bytes();
                chunk.copy_from_slice(&v[..chunk.len()]);
            }
            Some(b)
        }
        fn as_mut(&mut self) -> &mut [u8] {
            unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
        }
        fn as_ref(&self) -> &[u8] {
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
    }

    impl Drop for AlignedBuf {
        fn drop(&mut self) {
            unsafe { dealloc(self.ptr, Layout::from_size_align_unchecked(self.len, ALIGN)) }
        }
    }

    fn overlapped(offset: u64) -> OVERLAPPED {
        let mut ov = OVERLAPPED::default();
        ov.Anonymous.Anonymous.Offset = offset as u32;
        ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
        ov
    }

    fn read_at(h: HANDLE, buf: &mut AlignedBuf, offset: u64) -> windows::core::Result<()> {
        let mut ov = overlapped(offset);
        let mut n = 0u32;
        unsafe { ReadFile(h, Some(buf.as_mut()), Some(&mut n), Some(&mut ov)) }
    }

    fn write_at(h: HANDLE, buf: &AlignedBuf, offset: u64) -> windows::core::Result<()> {
        let mut ov = overlapped(offset);
        let mut n = 0u32;
        unsafe { WriteFile(h, Some(buf.as_ref()), Some(&mut n), Some(&mut ov)) }
    }

    /// 按模式读或写一块
    fn transfer(
        h: HANDLE,
        buf: &mut AlignedBuf,
        pattern: Pattern,
        offset: u64,
        name: &str,
    ) -> Result<(), Abort> {
        match pattern {
            Pattern::SeqRead | Pattern::RndRead => read_at(h, buf, offset),
            Pattern::SeqWrite | Pattern::RndWrite => write_at(h, buf, offset),
        }
        .map_err(|e| Abort::failed(format!("{name}时读写出错:{e}")))
    }

    fn alloc_failed() -> Abort {
        Abort::failed("分配缓冲区失败")
    }

    #[derive(Clone, Copy)]
    enum Pattern {
        SeqRead,
        SeqWrite,
        RndRead,
        RndWrite,
    }

    pub fn run(
        opts: &BenchOptions,
        timing: Timing,
        cancel: &CancelToken,
        rep: &mut Reporter<'_>,
    ) -> Result<CategoryResult, crate::Cancelled> {
        runner::category(Category::Disk, |r| {
            let size = opts.disk_size_mb.max(64) * 1024 * 1024;
            let loc = resolve_dir(
                opts.disk_dir.as_deref(),
                system_drive(),
                &std::env::temp_dir(),
            );
            r.detail = Some(format!(
                "测试位置 {},测试文件 {} MB",
                loc.label,
                size / 1_048_576
            ));
            let file = prepare(&loc, size, cancel, rep)?;

            let patterns = [
                (Pattern::SeqRead, 1),
                (Pattern::SeqWrite, 1),
                (Pattern::RndRead, 1),
                (Pattern::RndWrite, 1),
                (Pattern::RndRead, THREADS),
                (Pattern::RndWrite, THREADS),
            ];
            // 每跑一段(预热、每一轮)换一串随机偏移:偏移固定的话后几轮读的还是同一批位置,
            // 机械盘会吃到盘内缓存
            let mut call = 0u64;
            for (spec, (pattern, threads)) in SUBTESTS.iter().zip(patterns) {
                r.subtests.push(measure(*spec, timing, cancel, rep, |d| {
                    call += 1;
                    let seed = call.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    if threads == 1 {
                        single(&file, pattern, size, seed, spec.name, d, cancel)
                    } else {
                        multi(
                            &file.path, pattern, size, threads, seed, spec.name, d, cancel,
                        )
                    }
                })?);
            }
            Ok(())
        })
    }

    /// 建测试文件并写满随机数据:没写过的区域读起来不碰盘,会测出假的读取速度
    fn prepare(
        loc: &Location,
        size: u64,
        cancel: &CancelToken,
        rep: &mut Reporter<'_>,
    ) -> Result<TestFile, Abort> {
        if let Err(e) = std::fs::create_dir_all(&loc.dir) {
            return Err(Abort::failed(format!(
                "无法创建测试目录({}):{e}",
                loc.label
            )));
        }
        clean_leftovers(&loc.dir);
        let give_up = |reason: String| {
            if loc.remove_dir {
                let _ = std::fs::remove_dir(&loc.dir);
            }
            Abort::Failed(reason)
        };

        if let Some((free, _)) = hwinfo::disk_space(&loc.dir)
            && free < size + MARGIN
        {
            return Err(give_up(format!(
                "剩余空间不足:需要 {} MB,只有 {} MB",
                (size + MARGIN) / 1_048_576,
                free / 1_048_576
            )));
        }

        let path = loc
            .dir
            .join(format!("{FILE_PREFIX}{}.tmp", std::process::id()));
        let handle = open(&path, true).map_err(|e| give_up(format!("无法创建测试文件:{e}")))?;
        let file = TestFile {
            handle,
            path,
            dir: loc.dir.clone(),
            remove_dir: loc.remove_dir,
        };

        let fill = AlignedBuf::new(SEQ_BLOCK, 1).ok_or_else(alloc_failed)?;
        let blocks = size / SEQ_BLOCK as u64;
        for i in 0..blocks {
            cancel.check()?;
            if i % 16 == 0 {
                // 准备算在第一个子项(顺序读取)里,占它一小部分;接下来预热从 0 报起,
                // 进度条会停在这里不倒退
                rep.stage(
                    format!("准备测试文件 {}%", i * 100 / blocks),
                    PREP_SHARE * i as f64 / blocks as f64,
                );
            }
            write_at(file.handle, &fill, i * SEQ_BLOCK as u64)
                .map_err(|e| Abort::failed(format!("写入测试文件失败:{e}")))?;
        }
        Ok(file)
    }

    /// 清掉以前异常退出留下的测试文件(正常情况下不会有)
    fn clean_leftovers(dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(FILE_PREFIX) && name.ends_with(".tmp") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// 单线程跑一种模式,返回 MB/s(顺序)或 IOPS(随机);读写一出错立刻停
    fn single(
        file: &TestFile,
        pattern: Pattern,
        size: u64,
        seed: u64,
        name: &str,
        duration: Duration,
        cancel: &CancelToken,
    ) -> Result<f64, Abort> {
        let block = match pattern {
            Pattern::SeqRead | Pattern::SeqWrite => SEQ_BLOCK,
            _ => RND_BLOCK,
        };
        let mut buf = AlignedBuf::new(block, 7).ok_or_else(alloc_failed)?;
        let mut rng = XorShift((0xA5A5_5A5A_1234_5678 ^ seed) | 1);
        let slots = size / block as u64;
        let mut i = 0u64;
        let (ops, secs) = run_until(duration, cancel, || {
            let offset = match pattern {
                Pattern::SeqRead | Pattern::SeqWrite => (i % slots) * block as u64,
                _ => (rng.next() % slots) * block as u64,
            };
            i += 1;
            transfer(file.handle, &mut buf, pattern, offset, name)?;
            Ok(1.0)
        })?;
        Ok(match pattern {
            Pattern::SeqRead | Pattern::SeqWrite => ops * block as f64 / secs / 1e6,
            _ => ops / secs,
        })
    }

    /// 多线程随机 4K 里一个线程自己的句柄、缓冲区和随机数;drop 时关句柄
    struct Worker {
        handle: HANDLE,
        buf: AlignedBuf,
        rng: XorShift,
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }

    /// 多线程随机 4K,每个线程自己开一个句柄;返回总 IOPS。一个线程出错,其余线程跟着停
    #[allow(clippy::too_many_arguments)]
    fn multi(
        path: &Path,
        pattern: Pattern,
        size: u64,
        threads: usize,
        seed: u64,
        name: &str,
        duration: Duration,
        cancel: &CancelToken,
    ) -> Result<f64, Abort> {
        let slots = size / RND_BLOCK as u64;
        parallel_rate(
            (0..threads as u64).collect(),
            duration,
            cancel,
            |t| {
                let buf = AlignedBuf::new(RND_BLOCK, t + 11).ok_or_else(alloc_failed)?;
                let handle = open(path, false)
                    .map_err(|e| Abort::failed(format!("{name}时打开测试文件失败:{e}")))?;
                Ok(Worker {
                    handle,
                    buf,
                    rng: XorShift((0x1234_5678_9ABC_DEF1 ^ (t * 0x9E37) ^ seed) | 1),
                })
            },
            |w| {
                let offset = (w.rng.next() % slots) * RND_BLOCK as u64;
                transfer(w.handle, &mut w.buf, pattern, offset, name)?;
                Ok(1)
            },
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::Progress;
        use std::time::Duration;

        fn has_test_file(dir: &Path) -> bool {
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries.flatten().any(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.starts_with(FILE_PREFIX) && name.ends_with(".tmp")
                })
            })
        }

        /// 跑到一半取消,测试文件必须被删掉。测试目录是用户给的普通目录,
        /// 测试文件就建在这里:跑的过程中先确认它真的在,取消后再确认它没了
        #[test]
        fn 取消后不留测试文件() {
            let dir = std::env::temp_dir().join(format!("furnace-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let opts = BenchOptions {
                categories: vec![Category::Disk],
                disk_dir: Some(dir.clone()),
                disk_size_mb: 64,
                gpu_index: None,
                quick: true,
            };
            let cancel = CancelToken::new();
            let c2 = cancel.clone();
            let stopper = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(800));
                c2.cancel();
            });
            let mut saw_file = false;
            let mut sink = |_: Progress| saw_file |= has_test_file(&dir);
            let mut rep = Reporter::for_test(&mut sink);
            let r = run(&opts, Timing::for_options(&opts), &cancel, &mut rep);
            stopper.join().unwrap();
            assert!(r.is_err(), "应该是被取消");
            assert!(
                saw_file,
                "跑的过程中测试目录里没见到测试文件,测的不是这个目录"
            );
            let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
            assert!(left.is_empty(), "残留文件:{left:?}");
            std::fs::remove_dir(&dir).unwrap();
        }

        #[test]
        fn 测试位置() {
            let temp = Path::new(r"C:\Users\someone\AppData\Local\Temp");
            for choice in [None, Some(r"C:\"), Some("c:")] {
                let l = resolve_dir(choice.map(Path::new), 'C', temp);
                assert_eq!(l.dir, temp, "{choice:?}");
                assert!(!l.remove_dir);
                assert_eq!(l.label, "系统盘(C:)临时目录");
            }

            let l = resolve_dir(Some(Path::new(r"D:\")), 'C', temp);
            assert_eq!(l.dir, Path::new(r"D:\.furnace-bench"));
            assert!(l.remove_dir);
            assert_eq!(l.label, "D:");

            // 用户给的目录照用,哪怕和临时目录在同一个盘
            for dir in [r"C:\bench", r"D:\bench\data"] {
                let l = resolve_dir(Some(Path::new(dir)), 'C', temp);
                assert_eq!(l.dir, Path::new(dir));
                assert!(!l.remove_dir);
                assert_eq!(l.label, dir);
            }

            // 临时目录被改到了别的盘:选系统盘根目录不能被悄悄换到那个盘去
            let l = resolve_dir(Some(Path::new(r"C:\")), 'C', Path::new(r"E:\Temp"));
            assert_eq!(l.dir, Path::new(r"C:\.furnace-bench"));
            assert_eq!(l.label, "C:");
            let l = resolve_dir(None, 'C', Path::new(r"E:\Temp"));
            assert_eq!(l.label, "E: 盘临时目录");
        }
    }
}
