<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" width="112" alt="炉大师">
</p>

<h1 align="center">炉大师</h1>

<p align="center">
  <b>开源 · 无广告 · 不联网</b>
</p>

<p align="center">
  打开就能看全配置，点一下就能跑分。<br>
  没有广告，没有捆绑，没有弹窗，不装驱动，不要管理员权限。
</p>

<p align="center">
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%2F%2011-0f0d0c?style=flat-square&labelColor=ff6a1a">
  <img alt="MIT" src="https://img.shields.io/badge/license-MIT-0f0d0c?style=flat-square&labelColor=ff6a1a">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-0f0d0c?style=flat-square&labelColor=ff6a1a&logo=rust&logoColor=white">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-0f0d0c?style=flat-square&labelColor=ff6a1a&logo=tauri&logoColor=white">
  <img alt="零联网" src="https://img.shields.io/badge/%E8%81%94%E7%BD%91%E4%BB%A3%E7%A0%81-0%20%E8%A1%8C-0f0d0c?style=flat-square&labelColor=ff6a1a">
</p>

<p align="center">
  <a href="https://eternity4719.github.io/furnace/">官网</a> ·
  <a href="#下载">下载</a> ·
  <a href="#能做什么">能做什么</a> ·
  <a href="#为什么没有总分">为什么没有总分</a> ·
  <a href="docs/benchmarks.md">测试方法</a> ·
  <a href="#从源码构建">从源码构建</a>
</p>

<p align="center">
  <img src="docs/screenshots/overview.png" width="49%" alt="配置总览">
  <img src="docs/screenshots/result.png" width="49%" alt="跑分结果">
</p>

---

## 为什么做这个

想知道一台电脑是什么配置、性能怎么样，本来是几秒钟的事。常见的做法要么装一个会弹广告、会顺手装别的软件的全家桶，要么在 CPU-Z、GPU-Z、AIDA64、CrystalDiskMark 之间来回切。

炉大师只做两件事，并且把它们做干净：

- **看配置**：处理器、主板、内存、显卡、硬盘、显示器、系统、电池，一屏看全，一键复制成文字发群里、发闲鱼。
- **跑分**：处理器、内存、硬盘、显卡四项，三到五分钟跑完，每项给实测值。

**永远不做**：自动下载安装驱动、垃圾清理、系统优化、开机加速、要装内核驱动的监控（处理器温度、风扇转速只能这么读，会被杀软报毒）。显卡驱动只帮你一键打开厂商官网的下载页，装不装、装哪个你自己定。

## 能做什么

### 配置检测

| 类别 | 看得到什么 |
|---|---|
| 处理器 | 型号、核心 / 线程、基础 / 最大频率、L1 / L2 / L3 缓存、指令集（AVX2、AVX-512、SHA…）、插槽 |
| 主板 | 厂商、型号、BIOS 版本和日期 |
| 内存 | 总容量、通道（推测）、每条的容量 / 类型（DDR4 / DDR5）/ 标称速率 / **实际运行速率** / 厂商 / 型号 |
| 显卡 | 型号、显存（按 DXGI 读，超过 4 GB 也准）、驱动版本和日期、当前温度；NVIDIA / AMD / Intel 一键打开官方驱动下载页 |
| 硬盘 | 型号、容量、SSD / HDD、接口（NVMe / SATA / USB）、健康状态、盘符、各分区已用空间、当前温度（固态硬盘）；NVMe 盘还有通电时间、通电次数、累计写入、剩余寿命 |
| 显示器 | 型号（从 EDID 解析）、分辨率、刷新率、尺寸、生产日期 |
| 系统 | 版本、功能更新、内部版本号、安装日期 |
| 电池 | 设计容量、满充容量、损耗 |

读不到的显示"未知"，不瞎编。全部采集约 0.1 秒。

**序列号**（整机、主板、硬盘、内存、显示器）在详情页最下面，点了才读，查保修、二手验机对照机身标签时用。它只在本机显示，一键复制、分享图、历史记录、导出的 JSON 里都没有。

<p align="center">
  <img src="docs/screenshots/detail.png" width="80%" alt="配置详情">
</p>

### 跑分

| 大项 | 子项 | 单位 |
|---|---|---|
| 处理器 | 整数运算、浮点运算 × 单核 / 多核 | 次/秒 |
| 内存 | 读取、写入、拷贝 / 延迟 | GB/s / ns |
| 硬盘 | 顺序读写（1 MiB）、4K 随机读写（单线程 / 8 线程） | MB/s / IOPS |
| 显卡 | 通用计算（FP32 FMA）/ 3D 渲染（1080p 离屏） | GFLOPS / FPS |

- 每项预热后跑 3 轮取中位数，3 轮原始数据都留着
- 硬盘测试绕过系统缓存，测试文件**无论怎么结束都会被删掉**（包括进程被强行结束）
- 随时可以取消，1 秒内停下
- 跑的时候实时显示处理器实际频率、显卡温度、硬盘温度，结果里记下满载频率和最高温度；处理器满载时掉到基础频率以下、显卡或硬盘偏热，会提示你检查散热。处理器温度不读（要装驱动），满载频率没掉就说明没有过热降频
- 结果存在本地，可以导出 JSON、保存分享图，历史记录里任选两次逐项对比

每一项具体怎么测，写在 [测试方法说明](docs/benchmarks.md) 里。

跑完一键保存分享图，发群里直接看：

<p align="center">
  <img src="docs/screenshots/share.png" width="80%" alt="分享图">
</p>

<sub>以上截图的数据来自 Ryzen 9 9950X + DDR5-6400 + RTX 4060 Ti + 990 PRO。</sub>

## 为什么没有总分

处理器是"次/秒"，内存是 GB/s，硬盘是 IOPS，显卡是 FPS。把它们各自折算成分数再按某个比例加起来，那个比例怎么定都是拍脑袋：游戏玩家觉得显卡该占一半，剪视频的觉得处理器更要紧，开发者在意硬盘。

所以炉大师**只给实测值**，每一项都标明越高越好还是越低越好。和别的电脑比、和自己上次比，都逐项看涨了多少、跌了多少。

## 隐私

- 没有任何联网代码：没有统计、没有遥测、没有自动更新、没有广告、没有云端排行
- 序列号只在详情页点了才读、只在本机显示，不进一键复制、分享图、历史记录和导出文件
- 跑分记录只存在你自己的电脑上，在 `%APPDATA%\furnace\`；想放 U 盘随身带，在 exe 旁边建一个 `furnace-data` 文件夹，记录就改存到那里

和网络沾边的只有几个链接：关于页的项目主页、显卡的官方驱动下载页、缺 WebView2 时的微软下载页。都是你点了才用浏览器打开，程序本身不发任何请求。代码都在这里，可以自己查。

## 下载

到 [Releases](../../releases) 下载 `furnace_x.y.z_x64.exe`，**一个文件，不用安装，双击就能用**。不想用了直接删掉。

**系统要求**：Windows 10 / 11 64 位。界面靠系统的 Microsoft Edge WebView2 运行时显示：Windows 11 自带，大多数 Windows 10 也已经随 Edge 装好了；Windows Server 通常没有。检测不到时会弹窗，点确定就下载微软官方的安装程序，装好再打开炉大师。

**"Windows 已保护你的电脑"怎么办**：炉大师没有购买代码签名证书，第一次运行时 SmartScreen 会拦一下。点 **更多信息 → 仍要运行** 即可。不放心的话，先核对校验值：

```powershell
Get-FileHash .\furnace_x.y.z_x64.exe -Algorithm SHA256
```

输出的值和 Release 里 `SHA256SUMS.txt` 写的一致，就说明文件和这里发布的是同一个。

## 命令行

仓库里还有一个命令行版 `furnace-cli`，调试、批量测试用：

```
furnace-cli info [--json]                 查看硬件配置
furnace-cli bench [cpu memory disk gpu]   跑分(默认全部)
    --disk D:\       硬盘测试位置
    --size 1024      测试文件大小(MB)
    --gpu 0          指定显卡(序号见 --list)
    --json           结果输出 JSON
    --list           列出可测试的硬盘和显卡
```

## 从源码构建

需要：Rust（stable，MSVC 工具链）、Node.js、pnpm、Visual Studio 生成工具（C++ 桌面开发）。

```powershell
cd app
pnpm install
pnpm tauri dev        # 开发模式启动
pnpm tauri build      # 出 exe:target\release\furnace.exe
```

提交前的检查（CI 也跑这几条）：

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd app; pnpm build
```

### 目录

| 目录 | 说明 |
|---|---|
| [`crates/hwinfo`](crates/hwinfo) | 读取硬件配置，纯库，不依赖界面 |
| [`crates/bench`](crates/bench) | 跑分，纯库 |
| [`crates/cli`](crates/cli) | 命令行工具 `furnace-cli` |
| [`app/src-tauri`](app/src-tauri) | Tauri 后端，只做胶水 |
| [`app/src`](app/src) | 界面（React + TypeScript + Tailwind） |
| [`docs`](docs) | 测试方法说明 |

技术选型：Tauri 2 用系统自带的 WebView2 显示界面，不打包浏览器内核，整个程序只有十几 MB；跑分全部用 Rust 写，没有垃圾回收造成的抖动；显卡测试走 wgpu + DirectX 12。

## 许可证

[MIT](LICENSE)
