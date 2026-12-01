import { useState } from "react";
import type { BenchRecord, SensorReport } from "../lib/api";
import { api } from "../lib/api";
import { UNKNOWN, errText, fmtDate, fmtDuration, fmtMhz, fmtTemp } from "../lib/format";
import { BENCH_ORDER, machineRows } from "../lib/metrics";
import { renderShareImage } from "../lib/shareImage";
import CategoryBlock from "../components/CategoryBlock";
import { IconAlert, IconArrowLeft, IconFile, IconImage } from "../components/Icons";
import { useToast } from "../components/Toast";

/** 跑分时的频率和温度:一样都没读到(比如只测了内存)就不显示 */
function SensorBlock({ s }: { s: SensorReport }) {
  // 知道基础频率就写成 4.86 GHz(113%),不知道只写百分比
  const ghz = (pct: number) => {
    const p = `${Math.round(pct)}%`;
    return s.base_mhz != null ? `${fmtMhz((pct / 100) * s.base_mhz)}(${p})` : p;
  };
  const items: [string, string][] = [];
  if (s.cpu_avg_percent != null && s.cpu_min_percent != null) {
    items.push(["处理器多核满载", `平均 ${ghz(s.cpu_avg_percent)} · 最低 ${ghz(s.cpu_min_percent)}`]);
  }
  if (s.gpu_max_c != null) items.push(["显卡最高温度", fmtTemp(s.gpu_max_c)]);
  if (s.disk_max_c != null) items.push(["硬盘最高温度", fmtTemp(s.disk_max_c)]);
  if (items.length === 0 && s.alerts.length === 0) return null;
  return (
    <section className="rounded-md border border-ash-800 px-4 py-3">
      <div className="mb-2 text-xs tracking-[0.25em] text-ash-400">跑分时的频率和温度</div>
      <dl className="flex flex-wrap gap-x-8 gap-y-1.5">
        {items.map(([k, v]) => (
          <div key={k} className="flex gap-3">
            <dt className="text-ash-400">{k}</dt>
            <dd className="num selectable">{v}</dd>
          </div>
        ))}
      </dl>
      {s.alerts.length > 0 && (
        <ul className="mt-2.5 space-y-1">
          {s.alerts.map((a) => (
            <li key={a} className="flex items-start gap-2 text-warn">
              <IconAlert className="mt-0.5 h-4 w-4 shrink-0" />
              <span className="min-w-0">{a}</span>
            </li>
          ))}
        </ul>
      )}
      <p className="mt-2 text-xs text-hint">
        频率括号里是相对基础频率的百分比,睿频时超过 100%。处理器温度要装驱动才能读,炉大师不读;满载频率没掉下来就说明没有过热降频。
      </p>
    </section>
  );
}

interface Props {
  record: BenchRecord;
  /** 跑完了但没存进历史的原因;null = 已保存 */
  saveError?: string | null;
  back?: { label: string; onClick: () => void };
}

export default function ResultPage({ record, saveError, back }: Props) {
  const toast = useToast();
  const [busy, setBusy] = useState<"png" | "json" | null>(null);
  const duration = fmtDuration(record.started_at, record.finished_at);
  // 固定按 处理器 → 内存 → 硬盘 → 显卡 排
  const cats = BENCH_ORDER.map((c) => record.categories.find((x) => x.category === c)).filter(
    (c): c is NonNullable<typeof c> => c != null,
  );

  async function exportFile(kind: "png" | "json") {
    setBusy(kind);
    try {
      const path =
        kind === "png" ? await api.exportPng(record.id, renderShareImage(record)) : await api.exportJson(record);
      toast({
        text: kind === "png" ? "分享图已保存到下载文件夹" : "JSON 已导出到下载文件夹",
        sub: path,
        action: {
          label: "在文件夹中显示",
          onClick: () => {
            api.revealPath(path).catch((e) => toast({ text: `打开文件夹失败:${errText(e)}`, tone: "error" }));
          },
        },
      });
    } catch (e) {
      toast({ text: `${kind === "png" ? "保存分享图" : "导出 JSON"}失败:${errText(e)}`, tone: "error" });
    } finally {
      setBusy(null);
    }
  }

  const machine = machineRows(record.machine);

  return (
    <div className="page-in mx-auto flex w-full max-w-[1120px] flex-col gap-4 px-6 pt-5 pb-4">
      {back && (
        <button
          className="flex items-center gap-1.5 self-start text-xs text-ash-400 hover:text-ink"
          onClick={back.onClick}
        >
          <IconArrowLeft className="h-3.5 w-3.5" />
          {back.label}
        </button>
      )}

      {/* 标题行 */}
      <section className="flex flex-wrap items-end gap-x-6 gap-y-3">
        <div className="min-w-0 flex-1">
          <h1 className="text-[22px] font-semibold tracking-wide">跑分结果</h1>
          <div className="num mt-1 flex flex-wrap gap-x-4 gap-y-1 text-xs text-ash-400">
            <span>{fmtDate(record.started_at)}</span>
            {duration && <span>用时 {duration}</span>}
            <span>测试方法版本 {record.bench_version}</span>
            <span>炉大师 {record.app_version}</span>
          </div>
        </div>
        <div className="flex shrink-0 gap-2">
          <button
            className="flex items-center justify-center gap-2 rounded-md border border-ash-700 px-4 py-2 text-ash-400 transition-colors hover:border-ash-600 hover:text-ink disabled:opacity-50"
            onClick={() => exportFile("json")}
            disabled={busy != null}
          >
            <IconFile className="h-4 w-4" />
            {busy === "json" ? "正在导出…" : "导出 JSON"}
          </button>
          <button
            className="btn-forge flex items-center justify-center gap-2 rounded-md px-5 py-2 font-semibold"
            onClick={() => exportFile("png")}
            disabled={busy != null}
          >
            <IconImage className="h-4 w-4" />
            {busy === "png" ? "正在保存…" : "保存分享图"}
          </button>
        </div>
      </section>

      {/* 没存进历史:结果照常看,提醒先导出;用提示色不用报错色,结果本身没问题 */}
      {saveError && (
        <div className="flex items-start gap-2 rounded border border-warn/50 bg-warn/10 px-4 py-2.5">
          <IconAlert className="mt-0.5 h-4 w-4 shrink-0 text-warn" />
          <div className="selectable min-w-0 break-words">
            这次结果没存进历史记录:{saveError},可以先导出 JSON 保存
          </div>
        </div>
      )}

      {record.warnings.length > 0 && (
        <div className="flex items-start gap-2 rounded border border-warn/40 bg-warn/5 px-4 py-2.5">
          <IconAlert className="mt-0.5 h-4 w-4 shrink-0 text-warn" />
          <div className="min-w-0">
            <div className="text-xs text-ash-400">跑分时的提示</div>
            <ul>
              {record.warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          </div>
        </div>
      )}

      {/* 四个大项各一块 */}
      <div className="grid grid-cols-2 items-start gap-3">
        {cats.map((c) => (
          <CategoryBlock key={c.category} result={c} />
        ))}
      </div>
      <p className="text-xs text-hint">
        每项是 3 轮的中位数。各项单位不同,不折算、不相加;和别的电脑比,就拿同一项的数值直接比。
      </p>

      {record.sensors && <SensorBlock s={record.sensors} />}

      {/* 配置摘要 */}
      <section className="rounded-md border border-ash-800 px-4 py-3">
        <div className="mb-2 text-xs tracking-[0.25em] text-ash-400">测试时的配置</div>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-1.5">
          {machine.map(([k, v]) => (
            <div key={k} className="flex min-w-0 gap-3">
              <dt className="w-12 shrink-0 text-ash-400">{k}</dt>
              <dd className="selectable min-w-0 truncate" title={v ?? ""}>
                {v || UNKNOWN}
              </dd>
            </div>
          ))}
        </dl>
      </section>
    </div>
  );
}
