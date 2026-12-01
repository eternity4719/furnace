// 跑分中:界面只在收到进度事件、每秒一次的频率温度读数时更新,没有任何循环动画(会占 CPU/GPU,影响跑分结果)。
// 唯一的定时器是每秒刷一次"已用时间"的数字。

import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import type { BenchOptions, BenchRecord, Category, Progress, SensorSample, SubResult } from "../lib/api";
import { CATEGORY_NAMES, api, onBenchDone, onBenchProgress, onBenchSensors } from "../lib/api";
import { errText, fmtClock, fmtMhz, fmtNumber, fmtTemp } from "../lib/format";
import { heatAt, progressHeat } from "../lib/heat";
import { IconAlert } from "../components/Icons";
import { useToast } from "../components/Toast";

interface Props {
  /** 跑哪几项;接回刷新前的跑分又没记下选项时为 null,不画大项顺序 */
  options: BenchOptions | null;
  /** 每次开始跑分递增,保证同一次只调一次 start_benchmark */
  token: number;
  /** 界面刷新后接回后端正在跑的那次:只挂监听,不再调 start_benchmark */
  resume: boolean;
  /** 开始时刻(毫秒时间戳),已用时间从它算;接回时沿用刷新前记下的 */
  startedAt: number;
  /** saveError 不为 null:跑完了但没存进历史 */
  onFinished: (r: BenchRecord, saveError: string | null) => void;
  onCancelled: () => void;
  onFailed: () => void;
  /** 接回时跑分已经结束,结束事件在刷新期间发掉了、收不到 */
  onLost: () => void;
  onExit: () => void;
}

// StrictMode 开发模式下 effect 会跑两遍,用它挡住第二次 start
const started = new Set<number>();

/** 一项读数:读不到写"读不到",偏高变成提示色 */
function Reading({ label, value, hot, title }: { label: string; value: string | null; hot: boolean; title?: string }) {
  return (
    <span className="whitespace-nowrap" title={title}>
      <span className="text-hint">{label} </span>
      {value == null ? (
        <span className="text-hint">读不到</span>
      ) : (
        <span className={`num font-semibold ${hot ? "text-warn" : "text-ink"}`}>{value}</span>
      )}
    </span>
  );
}

/** 实时频率和温度 */
function SensorStrip({ s }: { s: SensorSample }) {
  const pct = s.cpu_percent != null ? `${Math.round(s.cpu_percent)}%` : null;
  const cpu = s.cpu_mhz != null ? `${fmtMhz(s.cpu_mhz)}(${pct})` : pct;
  return (
    <div className="mt-3 flex flex-wrap items-baseline gap-x-6 gap-y-1 text-[13px]">
      <Reading
        label="处理器实际频率"
        value={cpu}
        hot={s.cpu_low}
        title="括号里是相对基础频率的百分比,睿频时超过 100%。多核满载时掉到基础频率以下,多半是过热或供电受限在降频"
      />
      <Reading label="显卡温度" value={s.gpu_c != null ? fmtTemp(s.gpu_c) : null} hot={s.gpu_hot} />
      <Reading label="硬盘温度" value={s.disk_c != null ? fmtTemp(s.disk_c) : null} hot={s.disk_hot} />
      <span className="text-xs text-hint">处理器温度要装驱动才能读,炉大师不读;满载频率没掉就是没过热</span>
    </div>
  );
}

interface Done {
  category: Category;
  sub: SubResult;
}

export default function BenchPage(props: Props) {
  const { options, token, resume, startedAt, onFinished, onCancelled, onFailed, onLost, onExit } = props;
  const toast = useToast();
  const [progress, setProgress] = useState<Progress | null>(null);
  const [sensor, setSensor] = useState<SensorSample | null>(null);
  const [done, setDone] = useState<Done[]>([]);
  const [failed, setFailed] = useState<string | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [elapsed, setElapsed] = useState(() => Math.max(0, Math.floor((Date.now() - startedAt) / 1000)));
  const listEnd = useRef<HTMLDivElement>(null);

  // 回调放 ref 里,监听只注册一次
  const cbs = useRef({ onFinished, onCancelled, onFailed, onLost });
  useEffect(() => {
    cbs.current = { onFinished, onCancelled, onFailed, onLost };
  });

  useEffect(() => {
    let dead = false;
    let gotDone = false;
    let fns: UnlistenFn[] = [];
    const fail = (msg: string) => {
      setFailed(msg);
      cbs.current.onFailed();
    };
    // 几个监听分别注册:一个失败时把其余已经挂上的注销掉,不留泄漏
    Promise.allSettled([
      onBenchProgress((p) => {
        setProgress(p);
        const sub = p.finished;
        if (sub) setDone((d) => [...d, { category: p.category, sub }]);
      }),
      onBenchSensors(setSensor),
      onBenchDone((d) => {
        gotDone = true;
        if (d.status === "finished") cbs.current.onFinished(d.record, d.save_error);
        else if (d.status === "cancelled") cbs.current.onCancelled();
        else fail(d.message);
      }),
    ]).then((rs) => {
      const ok = rs.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
      const bad = rs.find((r) => r.status === "rejected");
      if (dead || bad) {
        ok.forEach((f) => f());
        if (!dead && bad) fail(`无法接收跑分进度:${errText(bad.reason)}`);
        return;
      }
      fns = ok;
      if (resume) {
        // 接回:监听挂好后再问一次,期间已经跑完就收不到结束事件了,别一直锁着导航
        api
          .benchStatus()
          .then((s) => {
            if (!dead && !gotDone && !s.running) cbs.current.onLost();
          })
          .catch(() => {});
        return;
      }
      // 监听挂好之后再开始,免得漏掉第一条进度
      if (options == null || started.has(token)) return;
      started.add(token);
      api.startBenchmark(options).catch((e) => fail(errText(e)));
    });
    return () => {
      dead = true;
      fns.forEach((f) => f());
    };
    // options、resume 和 token 一起变,只按 token 重跑
  }, [token]);

  useEffect(() => {
    if (failed) return;
    const id = window.setInterval(() => setElapsed(Math.max(0, Math.floor((Date.now() - startedAt) / 1000))), 1000);
    return () => window.clearInterval(id);
  }, [failed, startedAt]);

  // 新完成一项就把列表滚到底(瞬间跳,不做平滑滚动)
  useEffect(() => {
    listEnd.current?.scrollIntoView({ block: "nearest" });
  }, [done.length]);

  // 取消失败时跑分还在继续:只弹提示,按钮恢复,可以再点;不进失败状态(那样会丢掉取消按钮、导航也解不了锁)
  async function cancel() {
    setCancelling(true);
    try {
      await api.cancelBenchmark();
    } catch (e) {
      setCancelling(false);
      toast({ text: `取消失败:${errText(e)}`, tone: "error" });
    }
  }

  const fraction = progress?.fraction ?? 0;
  const pct = Math.round(fraction * 100);
  const current: Category | undefined = progress?.category ?? options?.categories[0];
  const curIdx = current != null && options ? options.categories.indexOf(current) : -1;

  return (
    <div className="mx-auto flex h-full w-full max-w-[1000px] min-h-0 flex-col px-6 pt-6 pb-4">
      {/* 当前阶段 + 已用时间 */}
      <div className="flex items-end gap-6">
        <div className="min-w-0 flex-1">
          <div className="text-xs tracking-[0.25em] text-ash-400">
            {failed ? "跑分中断" : current ? `正在测试 · ${CATEGORY_NAMES[current]}` : "正在跑分"}
          </div>
          <div className="mt-1 truncate text-[24px] font-semibold">
            {failed ? "没有跑完" : cancelling ? "正在取消,清理测试文件…" : (progress?.stage ?? "准备中…")}
          </div>
        </div>
        <div className="shrink-0 text-right">
          <div className="text-xs tracking-[0.25em] text-ash-400">已用时间</div>
          <div className="num text-[28px] leading-none">{fmtClock(elapsed)}</div>
        </div>
      </div>

      {/* 炉温条:颜色和宽度只在进度事件到达时变 */}
      <div className="mt-5 flex items-center gap-5">
        <div className="relative h-[18px] min-w-0 flex-1 overflow-hidden rounded-[3px] bg-ash-800">
          <div className="ticks absolute inset-0" />
          <div
            className="absolute inset-y-0 left-0 transition-[width] duration-300 ease-out"
            style={{
              width: `${pct}%`,
              background: `linear-gradient(90deg, ${heatAt(0.04)}, ${progressHeat(fraction)})`,
              boxShadow: `0 0 18px ${progressHeat(fraction)}`,
            }}
          >
            <div
              className="absolute inset-x-0 top-0 h-1/2"
              style={{ background: "linear-gradient(180deg, rgba(255,231,190,0.28), transparent)" }}
            />
          </div>
        </div>
        <div
          className="num w-[88px] shrink-0 text-right text-[40px] leading-none font-semibold"
          style={{ color: progressHeat(fraction) }}
        >
          {pct}
          <span className="text-[18px] text-ash-400">%</span>
        </div>
      </div>

      {/* 大项顺序;接回时没记下选了哪几项就不画 */}
      <ol className="mt-4 flex flex-wrap gap-2">
        {(options?.categories ?? []).map((c, i) => {
          const state = failed ? (i < curIdx ? "done" : "wait") : i < curIdx ? "done" : i === curIdx ? "now" : "wait";
          return (
            <li
              key={c}
              className={`flex items-center gap-2 rounded border px-3 py-1 text-xs ${
                state === "now"
                  ? "border-ember/60 text-ink"
                  : state === "done"
                    ? "border-ash-700 text-ash-400"
                    : "border-ash-800 text-hint"
              }`}
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  state === "now" ? "bg-ember" : state === "done" ? "bg-ash-400" : "bg-ash-700"
                }`}
              />
              {CATEGORY_NAMES[c]}
              {state === "done" && <span className="text-hint">完成</span>}
            </li>
          );
        })}
      </ol>

      {/* 实时频率和温度;第一条读数(开始后约 1 秒)到了才出现 */}
      {sensor && !failed && <SensorStrip s={sensor} />}

      {failed && (
        <div className="mt-4 flex items-start gap-3 rounded border border-fail/40 bg-fail/5 px-4 py-3">
          <IconAlert className="mt-0.5 h-4 w-4 shrink-0 text-fail" />
          <div className="min-w-0 flex-1">
            <div className="selectable break-words">{failed}</div>
          </div>
          <button
            className="shrink-0 rounded border border-ash-600 px-3 py-1 text-xs hover:border-ember hover:text-ember"
            onClick={onExit}
          >
            返回首页
          </button>
        </div>
      )}

      {/* 已完成子项 */}
      <div className="mt-5 mb-2 flex items-baseline gap-3">
        <h2 className="font-semibold">已完成</h2>
        <span className="text-xs text-ash-400">每项取 3 轮的中位数</span>
      </div>
      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto rounded border border-ash-800">
        {done.length === 0 ? (
          <div className="px-4 py-6 text-center text-hint">
            {resume ? "界面刷新过,刷新前跑完的项目这里不再列出,跑完后在结果页都能看到" : "第一项跑完会出现在这里"}
          </div>
        ) : (
          <table className="w-full table-fixed border-collapse">
            <colgroup>
              <col className="w-[80px]" />
              <col />
              <col className="w-[240px]" />
            </colgroup>
            <tbody>
              {done.map((d, i) => (
                <tr key={d.sub.id + i} className={i % 2 ? "bg-ash-900" : ""}>
                  <td className="px-3 py-2 text-[13px] text-ash-400">{CATEGORY_NAMES[d.category]}</td>
                  <td className="truncate px-3 py-2">{d.sub.name}</td>
                  <td className="num truncate px-3 py-2 text-right">
                    <span className="text-[15px] font-semibold text-ember">{fmtNumber(d.sub.value)}</span>{" "}
                    <span className="text-xs text-ash-400">{d.sub.unit}</span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <div ref={listEnd} />
      </div>

      <div className="mt-3 flex items-center gap-4">
        <p className="min-w-0 flex-1 text-xs text-hint">
          跑分期间别操作电脑、别开别的程序。界面保持静止,不占用显卡。
        </p>
        {!failed && (
          <button
            className="shrink-0 rounded border border-ash-600 px-5 py-2 text-ash-400 transition-colors hover:border-fail hover:text-fail disabled:opacity-50"
            onClick={cancel}
            disabled={cancelling}
          >
            {cancelling ? "正在取消…" : "取消跑分"}
          </button>
        )}
      </div>
    </div>
  );
}
