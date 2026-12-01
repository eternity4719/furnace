# 炉大师 — 开发方案

> 开源、轻量、无广告的 Windows 电脑配置查看 + 跑分工具。
> 本文件是给 Claude Code 的完整需求和执行计划，放在仓库根目录。

---

## 0. 给 Claude Code 的工作规则

1. 按第 8 节的里程碑**顺序**做，每完成一个里程碑就停下，汇报做了什么、怎么验收，等我确认再继续。
2. 每个里程碑结束前必须通过：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test`，前端 `pnpm build` 无报错。
3. **不准加任何联网代码**（统计、遥测、自动更新、广告、云端排行都不要），除非我明确要求。
4. **不准引入内核驱动**（WinRing0、PawnIO 等），v1 不需要管理员权限也能跑。原因：驱动会被杀软报毒。
5. 依赖能少就少，新增 crate / npm 包前说明理由。
6. 读不到的硬件信息显示"未知"，不准崩溃、不准编造数据。
7. 代码注释和提交信息用中文。

---

## 1. 产品定位

- **一句话**：打开就能看全配置，点一下就能跑分，没有广告、没有捆绑、不联网。
- **目标用户**：装机、买二手电脑验机、想知道自己电脑几斤几两的普通用户。
- **平台**：v1 只做 Windows 10/11 x64。代码结构上把 Windows 相关部分隔离，以后可加 Linux。
- **体积目标**：单个 exe ≤ 20 MB（不做安装包）。
- **分发**：GitHub Releases，开源，不上架应用商店。

### 名字与免责

- 中文名：**炉大师**
- 代码名 / 仓库名：`furnace`（炉 = furnace，顺便呼应"烤机"）。不要用 `ludashi` 这种拼音，和鲁大师撞拼音，搜索和投诉都麻烦。
- 不在界面和 README 里写"与鲁大师无关"之类的声明(2026-11-30 改定:此地无银三百两)。
- 不使用鲁大师的 logo、配色、界面布局和宣传语，视觉风格自己做（见第 6 节）。

---

## 2. 技术栈

| 部分 | 选型 | 理由 |
|---|---|---|
| 应用外壳 | **Tauri 2** | 用系统 WebView2，安装包只有几 MB，比 Electron / C# 自包含小一个数量级 |
| 后端 / 跑分 | **Rust** | 跑分性能接近 C++，没有 GC 抖动，结果稳定 |
| 前端 | **React + TypeScript + Vite** | 生态成熟，CC 写得最顺 |
| 样式 | Tailwind CSS | 少写 CSS 文件 |
| 图表 | 手写 SVG 或 `recharts`（二选一，倾向手写，省体积） | |
| 包管理 | cargo workspace + pnpm | |

### 主要 Rust 依赖

| 用途 | crate |
|---|---|
| WMI 查询 | `wmi` |
| Windows API（DXGI、显示器、注册表） | `windows` |
| CPU 详细信息（缓存、指令集） | `raw-cpuid` |
| 通用系统信息兜底 | `sysinfo` |
| NVIDIA 显卡温度/频率（可选，缺失不报错） | `nvml-wrapper` |
| 多线程跑分 | `rayon` |
| GPU 跑分 | `wgpu` |
| 序列化 | `serde`、`serde_json` |
| 错误处理 | `thiserror`、`anyhow` |
| 本地历史存储 | JSON 文件即可，不上数据库 |

---

## 3. 目录结构

```
furnace/
├─ Cargo.toml              # workspace
├─ PLAN.md                 # 本文件
├─ README.md
├─ LICENSE                 # MIT 或 GPL-3.0，我来定，先放 MIT
├─ crates/
│  ├─ hwinfo/              # 读取硬件配置，纯库，不依赖 Tauri
│  ├─ bench/               # 各项跑分，纯库
│  └─ cli/                 # 命令行工具：furnace-cli info / bench，调试和测试用
├─ app/
│  ├─ src-tauri/           # Tauri 后端，只做胶水，调用 hwinfo 和 bench
│  └─ src/                 # React 前端
└─ docs/
   └─ benchmarks.md        # 测试方法说明（公开透明）
```

**原则**：`hwinfo` 和 `bench` 不依赖 Tauri，先用 `cli` 跑通，再接界面。

---

## 4. 功能一：配置检测（crates/hwinfo）

### 4.1 数据模型（Rust struct，序列化为 JSON 给前端）

```
HardwareInfo
├─ cpu: 型号、厂商、核心数、线程数、基础频率、最大频率、L1/L2/L3 缓存、
│        支持的指令集（SSE4.2 / AVX2 / AVX-512 / SHA 等）、插槽
├─ motherboard: 厂商、型号、BIOS 版本、BIOS 日期
├─ memory: 总容量、通道推测、
│          条目列表 [插槽、容量、类型 DDR4/DDR5、标称频率、当前运行频率、厂商、型号]
├─ gpus: 列表 [名称、厂商、显存、驱动版本、驱动日期]
├─ disks: 列表 [型号、容量、类型 SSD/HDD、接口 NVMe/SATA/USB、健康状态(能读则读)]
├─ displays: 列表 [显示器名称、分辨率、刷新率、尺寸(能从 EDID 算则算)]
├─ os: 版本、Build 号、安装日期、系统位数
├─ battery: 可选 [设计容量、当前满充容量、损耗百分比]
└─ collected_at: 采集时间
```

### 4.2 数据来源和已知坑（必须按这个处理）

| 信息 | 来源 | 坑 |
|---|---|---|
| CPU | `Win32_Processor` + `raw-cpuid` | 型号字符串要 trim 多余空格 |
| 主板 / BIOS | `Win32_BaseBoard`、`Win32_BIOS` | 有的品牌机写 "To be filled by O.E.M."，当作未知 |
| 内存条 | `Win32_PhysicalMemory` | DDR5 的 `MemoryType` 常为 0，要看 `SMBIOSMemoryType`（26=DDR4，34=DDR5）；当前频率用 `ConfiguredClockSpeed` |
| 显卡 | DXGI（`IDXGIFactory1::EnumAdapters1`）为主，`Win32_VideoController` 补驱动版本 | `Win32_VideoController.AdapterRAM` 是 32 位，超过 4GB 会错，**显存必须用 DXGI 的 `DedicatedVideoMemory`**；过滤掉 "Microsoft Basic Render Driver" |
| 硬盘 | `root\Microsoft\Windows\Storage` 命名空间的 `MSFT_PhysicalDisk` | `MediaType` 3=HDD 4=SSD；`BusType` 17=NVMe 11=SATA 7=USB |
| 显示器 | `EnumDisplayDevices` + `EnumDisplaySettings`，名称从注册表 EDID 解析 | |
| 电池 | `Win32_Battery` + `root\WMI` 的 `BatteryStaticData` / `BatteryFullChargedCapacity` | 台式机没有，返回 None |

- 每一项独立采集，任何一项失败只把那一项标为"未知"，并把错误记到日志，不影响其他项。
- 全部采集目标耗时 < 2 秒，WMI 查询放后台线程。
- 序列号类信息（硬盘、主板序列号）**默认不采集**，保护隐私，导出截图时也不能出现。2026-12-01 改为：详情页点"显示序列号"才读、只在本机显示，数据结构和 `HardwareInfo` 分开，复制、分享图、历史、导出都带不进去。

---

## 5. 功能二：跑分（crates/bench）

### 5.1 测试项

| 大项 | 子项 | 方法 | 单位 |
|---|---|---|---|
| **CPU** | 整数 | 固定数据集的 SHA-256 + 素数筛 + 自写简易 LZ 压缩 | 次/秒 |
| | 浮点 | 分块 f64 矩阵乘法 + N-body 模拟 | 次/秒 |
| | 单核 / 多核 | 以上每项分别用 1 线程和全部线程（rayon）跑 | |
| **内存** | 读 / 写 / 拷贝带宽 | 512 MB 缓冲区顺序读、写、memcpy | GB/s |
| | 延迟 | 256 MB 随机指针追逐（pointer chasing） | ns |
| **硬盘** | 顺序读写 | 1 MiB 块，测试文件默认 1 GB（可选 256MB/1GB/4GB） | MB/s |
| | 随机 4K | 4 KiB 块，单线程和 8 线程 | IOPS |
| **显卡** | 计算 | wgpu compute shader 跑 FP32 FMA 循环 | GFLOPS |
| | 渲染 | 离屏 1920×1080 渲染固定场景（大量实例化方块 + 简单光照），固定时长计帧 | FPS |

### 5.2 跑分规则

- 每个子项：先预热 1 秒，再跑 3 轮，每轮约 3 秒，**取中位数**。
- 整套跑完目标 3~5 分钟，可以单独只跑某一大项。
- 跑分时界面显示当前项目和进度，可随时取消（取消要能在 1 秒内响应）。
- 硬盘测试：
  - 让用户选盘，默认系统盘；测试文件写在所选盘的临时目录。
  - 必须用 `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH`，缓冲区按扇区对齐，否则测的是系统缓存。
  - 跑前检查剩余空间，跑完（包括取消和异常）**必须删除测试文件**。
- 跑分前检测：笔记本没插电源时提示"建议插电跑分"；后台 CPU 占用 > 20% 时提示"关闭其他程序结果更准"。

### 5.3 结果口径（docs/benchmarks.md 公开）

- **不算分数、不算总分**（2026-11-30 改定）：每项只给实测值（次/秒、GB/s、ns、MB/s、IOPS、GFLOPS、FPS），各项单位不同，折算后加在一起没有意义。
- 每项标明越高越好还是越低越好（延迟越低越好），历史对比逐项看涨跌百分比。
- 结果带**测试方法版本号**（`bench_version`），改了任何一项的测试负载或计时口径就升版本；版本不同的两次结果对比时提示不能直接比。

---

## 6. 界面（app/src）

### 6.1 页面

1. **首页 / 总览**：顶部一个大号"开始跑分"按钮；下面四张卡片：CPU、显卡、内存、硬盘，各显示型号和关键参数；上次跑分的日期和代表性实测值（如有）。
2. **配置详情**：左侧分类（处理器 / 主板 / 内存 / 显卡 / 硬盘 / 显示器 / 系统 / 电池），右侧表格。每项右边有"复制"按钮，顶部"一键复制全部配置"（纯文本，方便发闲鱼、发群里）。
3. **跑分中**：当前测试名称、总进度条、已完成子项的实测值实时列出、取消按钮。
4. **结果页**：四大项各列出子项实测值，展开看 3 轮数据；按钮："保存分享图"（PNG，含配置摘要和关键实测值，不含序列号）、"导出 JSON"。
5. **历史记录**：本地保存的每次结果，可对比两次。

### 6.2 视觉

- 自己的风格，不要像鲁大师。主题：**深色底 + 炉火橙（#FF6A1A 左右）做强调色**，跑分时进度条像炉火升温。
- 字体用系统字体（微软雅黑 / Segoe UI），不打包字体文件，省体积。
- 窗口默认 1100×720，最小 900×600。
- 不要启动弹窗、不要托盘常驻、不要开机自启。

### 6.3 Tauri 命令（后端接口）

| 命令 | 说明 |
|---|---|
| `get_hardware_info()` | 返回 HardwareInfo |
| `list_disks_for_bench()` | 可测试的盘及剩余空间 |
| `start_benchmark(options)` | 开始跑分，通过事件 `bench://progress` 推进度，`bench://done` 推结果 |
| `cancel_benchmark()` | 取消 |
| `list_history()` / `delete_history(id)` | 历史记录 |
| `export_result(id, format)` | 导出 JSON / PNG |

历史记录存 `%APPDATA%\furnace\history\*.json`；exe 旁边有 `furnace-data` 文件夹时改存 `furnace-data\history\`（放 U 盘随身带用）。

---

## 7. 打包与发布

- **只发一个 exe，不做安装包**（2026-11-30 改定）：下载双击就能用，不想用直接删。
- WebView2：Win11 自带；启动时检测不到就弹窗提示去微软官网装。
- 没有代码签名证书，用户下载会弹 SmartScreen，README 里写清楚怎么"仍要运行"，并给出 SHA-256 校验值。
- 自动发版（2026-11-30 改定）：main 上 CI 通过后，`tauri.conf.json` 的版本号还没发布过就自动打包、打 `v` 标签、正式发布（不出草稿）。发新版 = 改版本号（tauri.conf.json、Cargo.toml、app/package.json 三处一致）再推到 main。
- Release 体积超过第 1 节目标时要报出来，找原因。

---

## 8. 里程碑（按顺序执行，每个做完停下验收）

### M0 — 项目骨架
- 建 cargo workspace、三个 crate、Tauri 2 + React + TS + Tailwind 项目。
- 一个空窗口能启动，显示"炉大师"。
- 配好 fmt / clippy / test，加 GitHub Actions 的 CI（只跑检查，不发版）。
- **验收**：`pnpm tauri dev` 能出窗口；CI 绿。

### M1 — 配置检测（命令行）
- 实现 `hwinfo` 全部字段，按第 4.2 节处理各种坑。
- `furnace-cli info` 输出格式化文本，`furnace-cli info --json` 输出 JSON。
- 给解析逻辑写单元测试（SMBIOSMemoryType 映射、EDID 解析、OEM 占位符过滤等），用写死的样例数据测，不依赖真机。
- **验收**：我在自己电脑上跑，和任务管理器 / CPU-Z 对得上。

### M2 — 配置界面
- 首页四卡片 + 配置详情页 + 一键复制。
- **验收**：界面显示和 M1 命令行结果一致，读不到的项显示"未知"。

### M3 — CPU 跑分
- 整数、浮点，单核、多核；预热 + 3 轮中位数；可取消。
- `furnace-cli bench cpu`。
- **验收**：同一台机器连跑 3 次，各项实测值波动 < 3%。

### M4 — 内存跑分
- 读 / 写 / 拷贝带宽 + 延迟。
- **验收**：带宽数量级和 AIDA64 一致（差距 < 20% 可接受）。

### M5 — 硬盘跑分
- 顺序读写、随机 4K；无缓冲 IO；测试文件必定清理（包括 Ctrl+C 中断）。
- **验收**：和 CrystalDiskMark 同盘同项数量级一致；跑完和中断后临时目录里都没有残留文件。

### M6 — 显卡跑分
- wgpu 计算 + 离屏渲染；多显卡时让用户选，默认独显。
- 没有可用 GPU 时跳过并标注，不崩溃。
- **验收**：独显实测值明显高于核显；连跑波动 < 5%。

### M7 — 结果页、历史
- 按第 5.3 节只给实测值，不算分。
- 跑分中页面、结果页、分享图、导出 JSON、历史记录与对比。
- 写 `docs/benchmarks.md`（每项测什么、怎么测）。
- **验收**：分享图里没有序列号；历史对比逐项显示涨跌。

### M8 — 打包发布
- 单个 exe；Release workflow；README（含截图、SmartScreen 说明、校验值）。
- **验收**：在一台干净的 Win10 和 Win11 上双击 exe 都能跑；体积达标。

---

## 9. v1 明确不做（以后再说）

- 在线排行榜 / 上传成绩（要服务器、要防作弊，v2 再做）
- 处理器温度、风扇、功耗监控（需要内核驱动，会报毒）。不用驱动的显卡温度、硬盘温度、处理器实际频率已经做了（2026-12-01，跑分时实时显示，结果里提示降频和过热）
- 烤机 / 稳定性测试
- 自动下载安装驱动、清理垃圾、系统优化——**永远不做**，这就是我们和鲁大师的区别。显卡驱动只做"一键打开厂商官网下载页"（2026-11-30 加，点了才用浏览器打开，程序本身不联网）
- Linux / macOS 版本

---

## 10. 风险备忘

- **杀软误报**：不用驱动、不注入、不改注册表启动项，降低误报；万一被报，向 Microsoft / 火绒 / 360 提交误报申诉。
- **GitHub 投诉**：名字、logo、界面都自己做，README 免责声明放显眼处。
- **跑分不准**：所有测试原始数据都保留，测试方法公开，接受用户质疑。
