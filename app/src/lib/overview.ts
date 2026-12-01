// 首页配置单:一行一个硬件,主信息(型号)+ 一两组关键参数

import type { HardwareInfo } from "./api";
import {
  UNKNOWN,
  fmtBinary,
  fmtDecimal,
  fmtInch,
  fmtLink,
  fmtMhz,
  diskUsage,
  fmtPercent,
  fmtResolution,
  fmtTemp,
  fmtVram,
  orUnknown,
} from "./format";
import { driverVendor } from "./hardwareRows";

export type OverviewKind =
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
  | "battery";

export interface OverviewRow {
  key: string;
  kind: OverviewKind;
  label: string;
  main: string;
  params: string[];
  /** 小标签,如"主显示器" */
  tag?: string;
  /** 显卡行:能打开官网驱动下载页的厂商 */
  driverVendor?: string;
  error?: string;
}

/** 把几段拼成一段,全空返回 null */
function join(parts: (string | null | undefined)[], sep = " "): string | null {
  const xs = parts.filter((x): x is string => x != null && x !== "");
  return xs.length > 0 ? xs.join(sep) : null;
}

export function buildOverview(info: HardwareInfo): OverviewRow[] {
  const err = (s: string) =>
    info.errors.find((e) => e.section === s || e.section === "全部")?.message;
  const rows: OverviewRow[] = [];

  const pc = info.computer;
  if (pc) {
    rows.push({
      key: "computer",
      kind: "computer",
      label: "整机",
      main: orUnknown(join([pc.manufacturer, pc.model])),
      params: [],
      error: err("整机"),
    });
  }

  const cpu = info.cpu;
  rows.push({
    key: "cpu",
    kind: "cpu",
    label: "处理器",
    main: orUnknown(cpu?.name),
    params: cpu
      ? [
          cpu.cores != null || cpu.threads != null
            ? `${cpu.cores ?? UNKNOWN} 核 ${cpu.threads ?? UNKNOWN} 线程`
            : `核心数${UNKNOWN}`,
          cpu.base_mhz != null ? fmtMhz(cpu.base_mhz) : cpu.max_mhz != null ? `最高 ${fmtMhz(cpu.max_mhz)}` : `频率${UNKNOWN}`,
        ]
      : [],
    error: err("处理器"),
  });

  const b = info.motherboard;
  rows.push({
    key: "board",
    kind: "board",
    label: "主板",
    main: orUnknown(join([b?.manufacturer, b?.product])),
    params: b ? [b.bios_version ? `BIOS ${b.bios_version}` : `BIOS ${UNKNOWN}`] : [],
    error: err("主板"),
  });

  const mem = info.memory;
  const first = mem?.modules[0];
  const speed = first?.configured_mts ?? first?.rated_mts;
  // 按厂商数条数:Corsair ×2
  const brands = new Map<string, number>();
  for (const m of mem?.modules ?? []) {
    const k = m.manufacturer ?? UNKNOWN;
    brands.set(k, (brands.get(k) ?? 0) + 1);
  }
  rows.push({
    key: "memory",
    kind: "memory",
    label: "内存",
    main: mem?.total_bytes != null
      ? `${fmtBinary(mem.total_bytes)}${first?.kind ? ` ${first.kind}` : ""}${speed ? `-${speed}` : ""}`
      : UNKNOWN,
    params: mem
      ? [
          mem.channels ? `${mem.channels}(推测)` : `通道${UNKNOWN}`,
          ...(brands.size > 0 ? [[...brands].map(([k, n]) => `${k} ×${n}`).join("、")] : []),
        ]
      : [],
    error: err("内存"),
  });

  const listRows = <T,>(kind: OverviewKind, label: string, items: T[], f: (x: T) => Omit<OverviewRow, "key" | "kind" | "label">) => {
    if (items.length === 0) {
      rows.push({ key: kind, kind, label, main: UNKNOWN, params: [], error: err(label) });
      return;
    }
    items.forEach((x, i) => rows.push({ key: `${kind}-${i}`, kind, label, ...f(x), error: i === 0 ? err(label) : undefined }));
  };

  listRows("gpu", "显卡", info.gpus, (g) => ({
    main: orUnknown(g.name),
    // 温度读到才显示:核显本来就没有,写"未知"是噪音
    params: [
      g.vram_bytes != null ? fmtVram(g.vram_bytes) : `显存${UNKNOWN}`,
      `驱动 ${orUnknown(g.driver_version)}`,
      ...(g.temperature_c != null ? [`当前 ${fmtTemp(g.temperature_c)}`] : []),
    ],
    driverVendor: driverVendor(g),
  }));

  listRows("disk", "硬盘", info.disks, (d) => {
    const used = diskUsage(d.partitions);
    return {
      main: orUnknown(d.model),
      params: [
        d.size_bytes != null ? fmtDecimal(d.size_bytes) : `容量${UNKNOWN}`,
        orUnknown(join([d.bus, d.media])),
        orUnknown(d.health),
        // 只放最要紧的剩余寿命,通电时间、写入量在详情页
        ...(d.health_detail ? [`剩余寿命 ${d.health_detail.life_left_percent}%`] : []),
        // 没有盘符的盘(没分区、被隐藏)读不到,不写
        ...(used ? [`已用 ${fmtDecimal(used[0])}(${fmtPercent(used[0], used[1])})`] : []),
        ...(d.temperature_c != null ? [`当前 ${fmtTemp(d.temperature_c)}`] : []),
      ],
    };
  });

  listRows("display", "显示器", info.displays, (d) => ({
    main: orUnknown(d.name),
    params: [
      orUnknown(fmtResolution(d.width, d.height)),
      d.refresh_hz != null ? `${d.refresh_hz} Hz` : `刷新率${UNKNOWN}`,
      d.diagonal_inch != null ? fmtInch(d.diagonal_inch) : `尺寸${UNKNOWN}`,
    ],
    tag: d.primary && info.displays.length > 1 ? "主显示器" : undefined,
  }));

  listRows("net", "网卡", info.network, (n) => ({
    main: orUnknown(n.name),
    params: [fmtLink(n.connected, n.speed_mbps)],
  }));

  // 声卡多个合成一行
  rows.push({
    key: "audio",
    kind: "audio",
    label: "声卡",
    main: info.audio.length > 0 ? info.audio.map((a) => orUnknown(a.name)).join("、") : UNKNOWN,
    params: [],
    error: err("声卡"),
  });

  const os = info.os;
  rows.push({
    key: "os",
    kind: "os",
    label: "系统",
    main: orUnknown(join([os?.name, os?.display_version])),
    params: os ? [os.build ? `内部版本 ${os.build}` : `内部版本${UNKNOWN}`, orUnknown(os.arch)] : [],
    error: err("系统"),
  });

  const bat = info.battery;
  if (bat) {
    rows.push({
      key: "battery",
      kind: "battery",
      label: "电池",
      main: orUnknown(bat.name),
      params: [
        bat.full_mwh != null ? `满充 ${bat.full_mwh} mWh` : `满充容量${UNKNOWN}`,
        bat.wear_percent != null ? `损耗 ${bat.wear_percent.toFixed(1)}%` : `损耗${UNKNOWN}`,
      ],
      error: err("电池"),
    });
  }

  return rows;
}
