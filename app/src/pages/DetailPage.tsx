import { useMemo, useRef, useState, type ReactNode } from "react";
import type { HardwareInfo, Serials } from "../lib/api";
import { api } from "../lib/api";
import { copyText } from "../lib/clipboard";
import { errText } from "../lib/format";
import {
  buildSections,
  groupCopyText,
  sectionCopyText,
  serialSection,
  type Row,
  type Section,
  type SectionKey,
} from "../lib/hardwareRows";
import CopyAllButton from "../components/CopyAllButton";
import DriverButton from "../components/DriverButton";
import { IconAlert, IconCheck, IconCopy } from "../components/Icons";
import { useToast } from "../components/Toast";

interface Props {
  info: HardwareInfo | null;
  infoError: string | null;
  onRetryInfo: () => void;
}

/** 配置详情:所有分类从上往下排在一页里,左边分类点了跳过去,滚动时跟着高亮 */
export default function DetailPage({ info, infoError, onRetryInfo }: Props) {
  const toast = useToast();
  // 序列号点了才读;"隐藏"只是收起来,再点显示不用重读(上次有读失败的项就重读,比如刚开机 WMI 超时)
  const [serials, setSerials] = useState<Serials | null>(null);
  const [showSerials, setShowSerials] = useState(false);
  const [loadingSerials, setLoadingSerials] = useState(false);
  const sections = useMemo(
    () => (info ? [...buildSections(info), serialSection(showSerials ? serials : null)] : []),
    [info, serials, showSerials],
  );

  async function revealSerials() {
    if (serials && serials.errors.length === 0) {
      setShowSerials(true);
      return;
    }
    setLoadingSerials(true);
    try {
      setSerials(await api.getSerials());
      setShowSerials(true);
    } catch (e) {
      toast({ text: `读取序列号失败:${errText(e)}`, tone: "error" });
    } finally {
      setLoadingSerials(false);
    }
  }

  // 序列号一节的标题右侧按钮和没显示时的说明
  const serialAction = showSerials ? (
    <button className="text-[13px] font-normal text-ash-400 hover:text-ember" onClick={() => setShowSerials(false)}>
      隐藏
    </button>
  ) : null;
  const serialNote = showSerials ? null : (
    <div className="flex items-center gap-4 rounded border border-ash-800 bg-ash-900 px-4 py-3">
      <div className="min-w-0 flex-1 text-[13px] leading-relaxed text-ash-400">
        整机、主板、硬盘、内存、显示器的序列号,查保修、二手验机对照机身标签时用。
        <br />
        只在这里显示,不会进一键复制、分享图、历史记录和导出文件。
      </div>
      <button
        className="shrink-0 rounded border border-ash-700 px-3 py-1.5 text-[13px] text-ink transition-colors hover:border-ember hover:text-ember disabled:opacity-50"
        onClick={revealSerials}
        disabled={loadingSerials}
      >
        {loadingSerials ? "正在读取…" : "显示序列号"}
      </button>
    </div>
  );
  const [active, setActive] = useState<SectionKey | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const refs = useRef(new Map<SectionKey, HTMLElement>());
  const current = active ?? sections[0]?.key;

  function jump(key: SectionKey) {
    setActive(key);
    const el = refs.current.get(key);
    const box = scroller.current;
    // 滚动区是 relative,分类块的 offsetTop 就是相对它的
    if (el && box) box.scrollTop = el.offsetTop;
  }

  function onScroll() {
    const box = scroller.current;
    if (!box) return;
    // 滚到底时高亮最后一个,否则取顶部已经越过的最后一个分类。
    // 例外:点了靠后的分类(目标在最后一屏,滚不到顶)也会滚到底,这时选中的分类标题还在视口里,就保持不变
    if (box.scrollTop + box.clientHeight >= box.scrollHeight - 4) {
      const el = current != null ? refs.current.get(current) : undefined;
      const visible = el != null && el.offsetTop >= box.scrollTop - 4 && el.offsetTop < box.scrollTop + box.clientHeight;
      if (!visible) setActive(sections[sections.length - 1]?.key ?? null);
      return;
    }
    // 看视口顶部往下一小段的那条线压在哪一节上:上一节只剩一截尾巴时就算到下一节
    // (原来要等下一节标题顶到最上面才换,显卡只剩尾部、硬盘占了大半屏时还亮着显卡)
    const line = box.scrollTop + Math.min(box.clientHeight * 0.25, 80);
    let hit = sections[0]?.key ?? null;
    for (const s of sections) {
      const el = refs.current.get(s.key);
      if (el && el.offsetTop <= line) hit = s.key;
    }
    setActive(hit);
  }

  if (!info) {
    return (
      <div className="page-in flex h-full items-center justify-center text-ash-400">
        {infoError ? (
          <div className="flex items-center gap-3">
            <span>读取配置失败:{infoError}</span>
            <button className="text-ember hover:text-heat-3" onClick={onRetryInfo}>
              重新读取
            </button>
          </div>
        ) : (
          "正在读取配置…"
        )}
      </div>
    );
  }

  return (
    <div className="page-in mx-auto flex h-full w-full max-w-[1120px] min-h-0 gap-5 px-6 pt-4 pb-3">
      {/* 分类 */}
      <nav className="flex w-[132px] shrink-0 flex-col gap-0.5 overflow-y-auto" aria-label="配置分类">
        {sections.map((s) => {
          const on = s.key === current;
          return (
            <button
              key={s.key}
              onClick={() => jump(s.key)}
              aria-current={on ? "true" : undefined}
              className={`relative flex items-center rounded px-3 py-[7px] text-left transition-colors ${
                on ? "bg-ash-850 text-ink" : "text-ash-400 hover:bg-ash-900 hover:text-ink"
              }`}
            >
              <span
                className={`absolute top-2 bottom-2 left-0 w-[3px] rounded ${on ? "bg-ember" : "bg-transparent"}`}
              />
              {s.title}
              {s.errors.length > 0 && <span className="ml-auto h-2 w-2 rounded-full bg-fail" title="读取失败" />}
              {s.groups.length > 1 && s.errors.length === 0 && countOf(s.key, s.groups.length) != null && (
                <span className="num ml-auto text-xs text-hint">{countOf(s.key, s.groups.length)}</span>
              )}
            </button>
          );
        })}
        <div className="mt-auto pt-3 text-xs leading-relaxed text-hint">
          采集于 <span className="num">{info.collected_at}</span>
          <br />
          用时 <span className="num">{info.elapsed_ms}</span> ms
        </div>
      </nav>

      {/* 表格 */}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="mb-3 flex items-center gap-3">
          <h2 className="text-[18px] font-semibold">配置详情</h2>
          <span className="text-[13px] text-ash-400">每个分类、每块硬盘和内存条都能单独复制</span>
          <span className="ml-auto" />
          <CopyAllButton info={info} />
        </div>
        <div ref={scroller} onScroll={onScroll} className="relative min-h-0 flex-1 overflow-x-hidden overflow-y-auto pr-2">
          {sections.map((s) => (
            <SectionBlock
              key={s.key}
              section={s}
              action={s.key === "serial" ? serialAction : null}
              note={s.key === "serial" ? serialNote : null}
              refCb={(el) => {
                if (el) refs.current.set(s.key, el);
                else refs.current.delete(s.key);
              }}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

function SectionBlock({
  section: s,
  refCb,
  action,
  note,
}: {
  section: Section;
  refCb: (el: HTMLElement | null) => void;
  /** 标题右侧的按钮 */
  action?: ReactNode;
  /** 标题下、条目上的说明 */
  note?: ReactNode;
}) {
  // 一节里有好几块(多块硬盘、多条内存)时,每块再单独给一个复制按钮
  const perGroup = s.groups.length > 1;
  return (
    <section ref={refCb} className="mb-5">
      <h3 className="mb-2 flex items-center gap-2 text-[16px] font-semibold">
        <span className="h-4 w-[3px] rounded bg-ember" />
        {s.title}
        <span className="ml-auto flex items-center gap-3">
          {action}
          {s.groups.length > 0 && <CopyBlockButton text={sectionCopyText(s)} label={s.title} />}
        </span>
      </h3>
      {note}
      {s.errors.length > 0 && (
        <div className="mb-2 flex items-start gap-2 rounded border border-fail/50 bg-fail/10 px-3 py-2">
          <IconAlert className="mt-0.5 h-4 w-4 shrink-0 text-fail" />
          <div className="min-w-0">
            {s.errors.map((e) => (
              <div key={e}>读取失败:{e}</div>
            ))}
          </div>
        </div>
      )}
      {s.empty && (
        <div className="rounded border border-ash-800 bg-ash-900 px-4 py-3 text-ash-400">{s.empty}</div>
      )}
      {s.groups.map((g, gi) => (
        <div key={gi} className="mb-3 last:mb-0">
          {g.title && (
            <div className="mb-1 flex items-center gap-2 px-1">
              <span className="min-w-0 truncate font-semibold text-heat-3">{g.title}</span>
              {g.badge && (
                <span className="num shrink-0 rounded border border-ember/50 px-1.5 text-xs text-ember">{g.badge}</span>
              )}
              <span className="ml-auto flex items-center gap-2">
                {g.driverVendor && <DriverButton vendor={g.driverVendor} />}
                {perGroup && <CopyBlockButton text={groupCopyText(s, g)} label={g.title} />}
              </span>
            </div>
          )}
          <div className="overflow-hidden rounded border border-ash-800 bg-ash-900">
            {g.rows.map((r, ri) => (
              <InfoRow key={r.label + ri} row={r} first={ri === 0} />
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}

/** 目录里分类名后面的个数。内存分组里第一组是总览,不算条数;序列号是各种设备混在一起,不标个数 */
function countOf(key: SectionKey, groups: number): number | null {
  if (key === "serial") return null;
  return key === "memory" ? groups - 1 : groups;
}

/** 复制一块或一节的小按钮 */
function CopyBlockButton({ text, label }: { text: string; label: string }) {
  const toast = useToast();
  const [copied, setCopied] = useState(false);
  async function copy() {
    if (!(await copyText(text))) {
      toast({ text: "复制失败,剪贴板不可用", tone: "error" });
      return;
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  }
  return (
    <button
      onClick={copy}
      aria-label={`复制${label}`}
      className={`flex shrink-0 items-center gap-1 rounded border px-1.5 py-px text-xs font-normal transition-colors ${
        copied ? "border-rise/50 text-rise" : "border-ash-700 text-ash-400 hover:border-ember hover:text-ember"
      }`}
    >
      {copied ? <IconCheck className="h-3.5 w-3.5" /> : <IconCopy className="h-3.5 w-3.5" />}
      {copied ? "已复制" : "复制"}
    </button>
  );
}

function InfoRow({ row, first }: { row: Row; first: boolean }) {
  const lines = row.value.split("\n");
  return (
    <div
      className={`grid grid-cols-[112px_minmax(0,1fr)] items-start gap-3 px-3 py-[7px] transition-colors hover:bg-ash-850 ${
        first ? "" : "border-t border-ash-800/70"
      }`}
    >
      <div className="pt-px text-[13px] text-ash-400">{row.label}</div>
      <div className={`selectable min-w-0 break-words ${row.value === "未知" ? "text-hint" : "text-ink"}`}>
        {lines.map((l, i) => (
          <div key={i}>{l}</div>
        ))}
      </div>
    </div>
  );
}
