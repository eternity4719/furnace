// 把 HardwareInfo 摊成"分类 → 条目组 → 名称/值"三层,配置详情页按它画表格、按行复制

import type { DiskHealth, Gpu, HardwareInfo, NamedSerial, Serials } from "./api";
import {
  UNKNOWN,
  fmtBinary,
  fmtCache,
  fmtCoresThreads,
  fmtDecimal,
  fmtHours,
  fmtInch,
  fmtLink,
  fmtMbps,
  fmtMhz,
  fmtMts,
  diskUsage,
  fmtPercent,
  fmtResolution,
  fmtTemp,
  fmtVram,
  mapOr,
  orUnknown,
} from "./format";

export interface Row {
  label: string;
  /** 多行值用 \n 分隔,复制时换成逗号 */
  value: string;
}

export interface Group {
  title?: string;
  badge?: string;
  /** 显卡组:能打开官网驱动下载页的厂商 */
  driverVendor?: string;
  rows: Row[];
}

/** 后端 open_driver_page 认的厂商(值和 Gpu.vendor 一样) */
const DRIVER_VENDORS = ["NVIDIA", "AMD", "Intel"];

/** 这块显卡能不能一键打开官网驱动页;能就返回厂商名 */
export function driverVendor(g: Gpu): string | undefined {
  return g.vendor != null && DRIVER_VENDORS.includes(g.vendor) ? g.vendor : undefined;
}

export type SectionKey =
  | "computer"
  | "cpu"
  | "board"
  | "memory"
  | "gpu"
  | "disk"
  | "display"
  | "net"
  | "audio"
  | "os"
  | "battery"
  | "serial";

export interface Section {
  key: SectionKey;
  /** 也是后端 errors.section 的名字 */
  title: string;
  groups: Group[];
  /** 没有条目时的说明(如"无电池") */
  empty?: string;
  errors: string[];
}

function row(label: string, value: string | null | undefined): Row {
  return { label, value: orUnknown(value) };
}

/** 硬盘健康详情的几行;读不到(SATA 盘、U 盘)就一行都不加 */
function healthRows(h: DiskHealth | null): Row[] {
  if (h == null) return [];
  return [
    row("剩余寿命", `${h.life_left_percent}%`),
    row("通电时间", fmtHours(h.power_on_hours)),
    row("通电次数", `${h.power_cycles} 次`),
    row("累计写入", fmtDecimal(h.written_bytes)),
    row("累计读取", fmtDecimal(h.read_bytes)),
    row("异常断电", `${h.unsafe_shutdowns} 次`),
    row("数据错误", h.media_errors > 0 ? `${h.media_errors} 次` : "0 次(正常)"),
    row("严重警告", h.critical_warning !== 0 ? "有,硬盘自己报了问题,尽快备份数据" : "无"),
  ];
}

function rowCopyText(r: Row): string {
  return `${r.label}:${r.value.split("\n").join(",")}`;
}

/** 复制一块(一块硬盘、一条内存):`【硬盘】Samsung SSD 990 PRO 2TB` 下面逐行"名称:值" */
export function groupCopyText(s: Section, g: Group): string {
  const head = g.title ? `【${s.title}】${g.title}` : `【${s.title}】`;
  return [head, ...g.rows.map(rowCopyText)].join("\n");
}

/** 复制一整节:有组名的组先写组名,下面的行缩进两格 */
export function sectionCopyText(s: Section): string {
  const lines = [`【${s.title}】`];
  for (const g of s.groups) {
    if (g.title) lines.push(g.title);
    const indent = g.title ? "  " : "";
    lines.push(...g.rows.map((r) => indent + rowCopyText(r)));
  }
  return lines.join("\n");
}

export function buildSections(info: HardwareInfo): Section[] {
  const errorsOf = (title: string) =>
    info.errors.filter((e) => e.section === title || e.section === "全部").map((e) => e.message);

  const cpu = info.cpu;
  const board = info.motherboard;
  const mem = info.memory;
  const os = info.os;
  const bat = info.battery;

  const sections: Section[] = [
    {
      key: "cpu",
      title: "处理器",
      errors: errorsOf("处理器"),
      groups: [
        {
          rows: [
            row("型号", cpu?.name),
            row("厂商", cpu?.vendor),
            row("核心 / 线程", cpu ? fmtCoresThreads(cpu.cores, cpu.threads) : null),
            row("基础频率", mapOr(cpu?.base_mhz, fmtMhz)),
            row("最大频率", mapOr(cpu?.max_mhz, fmtMhz)),
            row("缓存", cpu && cpu.caches.length > 0 ? cpu.caches.map(fmtCache).join("\n") : null),
            row("指令集", cpu && cpu.features.length > 0 ? cpu.features.join(" ") : null),
            row("插槽", cpu?.socket),
          ],
        },
      ],
    },
    {
      key: "board",
      title: "主板",
      errors: errorsOf("主板"),
      groups: [
        {
          rows: [
            row("厂商", board?.manufacturer),
            row("型号", board?.product),
            row(
              "BIOS",
              board
                ? board.bios_vendor && board.bios_version
                  ? `${board.bios_vendor} ${board.bios_version}`
                  : (board.bios_vendor ?? board.bios_version)
                : null,
            ),
            row("BIOS 日期", board?.bios_date),
          ],
        },
      ],
    },
    {
      key: "memory",
      title: "内存",
      errors: errorsOf("内存"),
      groups: [
        {
          rows: [
            row("总容量", mapOr(mem?.total_bytes, fmtBinary)),
            row("通道", mapOr(mem?.channels, (c) => `${c}(推测)`)),
            row("条数", mem ? `${mem.modules.length} 条` : null),
          ],
        },
        ...(mem?.modules ?? []).map((m, i) => ({
          title: m.slot ?? `第 ${i + 1} 条`,
          rows: [
            row("容量", mapOr(m.capacity_bytes, fmtBinary)),
            row("类型", m.kind),
            row("运行速率", mapOr(m.configured_mts, fmtMts)),
            row("标称速率", mapOr(m.rated_mts, fmtMts)),
            row("厂商", m.manufacturer),
            row("型号", m.part_number),
          ],
        })),
      ],
    },
    {
      key: "gpu",
      title: "显卡",
      errors: errorsOf("显卡"),
      empty: info.gpus.length === 0 ? "没有读到显卡" : undefined,
      groups: info.gpus.map((g) => ({
        title: orUnknown(g.name),
        driverVendor: driverVendor(g),
        rows: [
          row("型号", g.name),
          row("厂商", g.vendor),
          row("显存", mapOr(g.vram_bytes, fmtVram)),
          row("驱动版本", g.driver_version),
          row("驱动日期", g.driver_date),
          row("当前温度", mapOr(g.temperature_c, fmtTemp)),
        ],
      })),
    },
    {
      key: "disk",
      title: "硬盘",
      errors: errorsOf("硬盘"),
      empty: info.disks.length === 0 ? "没有读到硬盘" : undefined,
      groups: info.disks.map((d) => {
        const used = diskUsage(d.partitions);
        // 每个盘符一行:C:  已用 296 GB / 540 GB(55%);读不到空间的(BitLocker 锁着等)只写盘符
        const parts = d.letters.map((letter) => {
          const p = d.partitions.find((x) => x.letter === letter);
          if (!p) return letter;
          const u = p.total_bytes - p.free_bytes;
          return `${letter}  已用 ${fmtDecimal(u)} / ${fmtDecimal(p.total_bytes)}(${fmtPercent(u, p.total_bytes)})`;
        });
        return {
          title: orUnknown(d.model),
          badge: d.letters.length > 0 ? d.letters.join(" ") : undefined,
          rows: [
            row("型号", d.model),
            row("容量", mapOr(d.size_bytes, fmtDecimal)),
            row("类型", d.media),
            row("接口", d.bus),
            row("健康", d.health),
            ...healthRows(d.health_detail),
            row("当前温度", mapOr(d.temperature_c, fmtTemp)),
            row(
              "已用空间",
              used ? `${fmtDecimal(used[0])} / ${fmtDecimal(used[1])}(${fmtPercent(used[0], used[1])})` : null,
            ),
            row("分区", parts.length > 0 ? parts.join("\n") : null),
          ],
        };
      }),
    },
    {
      key: "display",
      title: "显示器",
      errors: errorsOf("显示器"),
      empty: info.displays.length === 0 ? "没有读到显示器" : undefined,
      groups: info.displays.map((d) => ({
        title: orUnknown(d.name),
        badge: d.primary ? "主显示器" : undefined,
        rows: [
          row("型号", d.name),
          row("厂商", d.manufacturer),
          row("分辨率", fmtResolution(d.width, d.height)),
          row("刷新率", mapOr(d.refresh_hz, (r) => `${r} Hz`)),
          row("尺寸", mapOr(d.diagonal_inch, fmtInch)),
          row("生产日期", d.manufactured),
          row("主显示器", d.primary ? "是" : "否"),
        ],
      })),
    },
    {
      key: "net",
      title: "网卡",
      errors: errorsOf("网卡"),
      empty: info.network.length === 0 ? "没有读到网卡" : undefined,
      groups: info.network.map((n) => ({
        title: orUnknown(n.name),
        badge: n.connected ? "已连接" : undefined,
        rows: [
          row("名称", n.name),
          row("状态", fmtLink(n.connected, null)),
          row("速率", n.connected ? mapOr(n.speed_mbps, fmtMbps) : "未连接"),
        ],
      })),
    },
    {
      key: "audio",
      title: "声卡",
      errors: errorsOf("声卡"),
      empty: info.audio.length === 0 ? "没有读到声卡" : undefined,
      groups:
        info.audio.length === 0
          ? []
          : [{ rows: info.audio.map((a, i) => row(info.audio.length > 1 ? `声卡 ${i + 1}` : "名称", a.name)) }],
    },
    {
      key: "os",
      title: "系统",
      errors: errorsOf("系统"),
      groups: [
        {
          rows: [
            row("版本", os?.name),
            row("功能更新", os?.display_version),
            row("内部版本", os?.build),
            row("位数", os?.arch),
            row("安装日期", os?.install_date),
          ],
        },
      ],
    },
  ];

  // 整机型号只有品牌机、笔记本才有,放最前面
  const pc = info.computer;
  if (pc != null) {
    sections.unshift({
      key: "computer",
      title: "整机",
      errors: errorsOf("整机"),
      groups: [{ rows: [row("厂商", pc.manufacturer), row("型号", pc.model)] }],
    });
  }

  const batteryErrors = errorsOf("电池");
  sections.push({
    key: "battery",
    title: "电池",
    errors: batteryErrors,
    // 读取失败时电池也是 null,这时不能说"台式机"
    empty: bat == null ? (batteryErrors.length > 0 ? UNKNOWN : "无电池(台式机)") : undefined,
    groups:
      bat == null
        ? []
        : [
            {
              rows: [
                row("名称", bat.name),
                row("设计容量", mapOr(bat.design_mwh, (v) => `${v} mWh`)),
                row("满充容量", mapOr(bat.full_mwh, (v) => `${v} mWh`)),
                row("损耗", mapOr(bat.wear_percent, (v) => `${v.toFixed(1)}%`)),
              ],
            },
          ],
  });

  return sections;
}

/** 序列号这一节的标题;没读之前 groups 为空,详情页显示"显示序列号"按钮 */
export const SERIAL_TITLE = "序列号";

/** 序列号一节:每个设备一块,块标题是"硬盘 · 型号"这种,一行序列号(块标题旁能单独复制,查保修时用)。
 *  整机序列号只有品牌机有,读不到就不列,免得组装机多一行"未知" */
export function serialSection(s: Serials | null): Section {
  if (s == null) return { key: "serial", title: SERIAL_TITLE, groups: [], errors: [] };
  const one = (title: string, serial: string | null): Group => ({ title, rows: [row("序列号", serial)] });
  // 标题前面写上是什么设备:光一个"P0 CHANNEL A / DIMM 1"看不出是内存
  const list = (kind: string, items: NamedSerial[]) =>
    items.map((d, i) => one(`${kind} · ${d.name ?? `第 ${i + 1} 个`}`, d.serial));
  return {
    key: "serial",
    title: SERIAL_TITLE,
    errors: s.errors.map((e) => `${e.section}:${e.message}`),
    groups: [
      ...(s.computer != null ? [one("整机", s.computer)] : []),
      one("主板", s.motherboard),
      ...list("硬盘", s.disks),
      ...list("内存", s.memory),
      ...list("显示器", s.displays),
    ],
  };
}
