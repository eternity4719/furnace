// 格式化:口径和后端纯文本配置单(crates/hwinfo/src/text.rs)保持一致

import type { Cache } from "./api";

export const UNKNOWN = "未知";

export function orUnknown(v: string | null | undefined): string {
  return v == null || v === "" ? UNKNOWN : v;
}

/** 错误转成给人看的一句话:后端返回的是字符串,前端异常取 message,不显示 "Error: " 前缀 */
export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

/** 值为 null 时返回 null,否则套格式函数 */
export function mapOr<T>(v: T | null | undefined, f: (x: T) => string): string | null {
  return v == null ? null : f(v);
}

/** 后端给的数字可能是 null(JSON 里没有 NaN,序列化成 null),格式化前先挡掉 */
function bad(v: number): boolean {
  return !Number.isFinite(v);
}

/** 按显示口径取整:三位数取整,其余保留一位小数 */
function roundShown(v: number): number {
  return v >= 100 ? Math.round(v) : Math.round(v * 10) / 10;
}

function trimNumber(v: number, unit: string): string {
  // 三位数就不带小数(512.1 GB 显示成 512 GB);15.97 GB 显示成 16 GB
  const r = roundShown(v);
  return Number.isInteger(r) ? `${r} ${unit}` : `${r.toFixed(1)} ${unit}`;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** 按 base 进位;先按显示口径取整再判断,1023.96 MB 进成 1 GB,不会显示成 1024 MB */
function scaled(bytes: number, base: number): string {
  if (bad(bytes)) return UNKNOWN;
  let v = bytes;
  let i = 0;
  while (roundShown(v) >= base && i < UNITS.length - 1) {
    v /= base;
    i++;
  }
  return trimNumber(v, UNITS[i]);
}

/** 按 1024 进位:内存容量 */
export function fmtBinary(bytes: number): string {
  return scaled(bytes, 1024);
}

/** 按 1000 进位:硬盘容量,和厂商标称一致 */
export function fmtDecimal(bytes: number): string {
  return scaled(bytes, 1000);
}

/** 显存:1 GB 以上四舍五入到整 GB(DXGI 报的值会扣掉保留区) */
export function fmtVram(bytes: number): string {
  if (bad(bytes)) return UNKNOWN;
  const gib = bytes / 1024 ** 3;
  if (gib < 1) return fmtBinary(bytes);
  return `${Math.round(gib)} GB`;
}

export function fmtMhz(mhz: number): string {
  if (bad(mhz)) return UNKNOWN;
  return `${(mhz / 1000).toFixed(2)} GHz`;
}

function fmtKb(kb: number): string {
  if (bad(kb)) return UNKNOWN;
  return kb >= 1024 && kb % 1024 === 0 ? `${kb / 1024} MB` : `${kb} KB`;
}

/** `L1 数据 16 × 48 KB` */
export function fmtCache(c: Cache): string {
  return `L${c.level} ${c.kind} ${c.count} × ${fmtKb(c.size_kb)}`;
}

export function fmtCoresThreads(cores: number | null, threads: number | null): string | null {
  if (cores == null && threads == null) return null;
  return `${cores ?? UNKNOWN} 核 / ${threads ?? UNKNOWN} 线程`;
}

export function fmtResolution(w: number | null, h: number | null): string | null {
  return w != null && h != null ? `${w}×${h}` : null;
}

/** 硬盘所有分区加起来的(已用, 总共);一个分区都没读到返回 null。和后端 Disk::used_space 同口径 */
export function diskUsage(parts: { total_bytes: number; free_bytes: number }[]): [number, number] | null {
  if (parts.length === 0) return null;
  const total = parts.reduce((s, p) => s + p.total_bytes, 0);
  const free = parts.reduce((s, p) => s + p.free_bytes, 0);
  return [Math.max(0, total - free), total];
}

/** 占比,取整:`56%` */
export function fmtPercent(part: number, whole: number): string {
  return whole > 0 ? `${Math.round((part / whole) * 100)}%` : UNKNOWN;
}

/** 通电时间:`10279 小时(约 428 天)`,和后端配置单文字同口径 */
export function fmtHours(h: number): string {
  if (bad(h)) return UNKNOWN;
  return `${h} 小时(约 ${Math.floor((h + 12) / 24)} 天)`;
}

/** 温度取整:`45 °C` */
export function fmtTemp(v: number): string {
  if (bad(v)) return UNKNOWN;
  return `${Math.round(v)} °C`;
}

export function fmtInch(v: number): string {
  if (bad(v)) return UNKNOWN;
  return `${v.toFixed(1)} 英寸`;
}

/** 网卡速率:1000 Mbps 及以上换成 Gbps(2500 → 2.5 Gbps) */
export function fmtMbps(v: number): string {
  if (bad(v)) return UNKNOWN;
  if (v < 1000) return `${v} Mbps`;
  return `${Number((v / 1000).toFixed(2))} Gbps`;
}

/** 网卡连接状态 + 速率 */
export function fmtLink(connected: boolean, speed: number | null): string {
  if (!connected) return "未连接";
  return speed != null ? `已连接 ${fmtMbps(speed)}` : "已连接";
}

export function fmtMts(v: number): string {
  if (bad(v)) return UNKNOWN;
  return `${v} MT/s`;
}

// ---------------------------------------------------------------- 跑分数字

/**
 * 原始数据:三位数起取整、带千分位,小数按量级保留位数。
 * 量级按舍入后的值定:999.6 写成 "1,000"、99.96 写成 "100"、9.996 写成 "10.0",不会出现 "1000" "100.0" 这种跨档写法
 */
export function fmtNumber(v: number): string {
  if (bad(v)) return UNKNOWN;
  const a = Math.abs(v);
  if (a >= 99.95) return Math.round(v).toLocaleString("en-US");
  if (a >= 9.995) return v.toFixed(1);
  return v.toFixed(2);
}

// ---------------------------------------------------------------- 时间

/** 后端时间是本地时间 `2026-11-30 10:56:56`,界面只显示到分钟 */
export function fmtDate(s: string): string {
  if (!s) return UNKNOWN;
  return s.length >= 16 ? s.slice(0, 16) : s;
}

function parseLocal(s: string): number {
  return s ? new Date(s.replace(" ", "T")).getTime() : NaN;
}

/** 两个时间之间的时长,如 `4 分 12 秒`;解析不了返回 null */
export function fmtDuration(start: string, end: string): string | null {
  const ms = parseLocal(end) - parseLocal(start);
  if (!Number.isFinite(ms) || ms < 0) return null;
  const sec = Math.round(ms / 1000);
  const m = Math.floor(sec / 60);
  return m > 0 ? `${m} 分 ${sec % 60} 秒` : `${sec} 秒`;
}

/** 已用时间 `03:12` */
export function fmtClock(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

// ---------------------------------------------------------------- 对比

/** 变化百分比;旧值为 0 或缺失时返回 null */
export function changePct(oldV: number | null, newV: number | null): number | null {
  if (oldV == null || newV == null || bad(oldV) || bad(newV) || oldV === 0) return null;
  return ((newV - oldV) / oldV) * 100;
}
