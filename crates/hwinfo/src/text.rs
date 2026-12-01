//! 纯文本配置单:命令行输出和界面上"一键复制全部配置"共用这一份,保证两边一致。

use crate::parse::{format_binary, format_decimal, format_vram};
use crate::{DiskHealth, HardwareInfo};
use std::fmt::Write;

const UNKNOWN: &str = "未知";

fn or_unknown(v: Option<String>) -> String {
    v.unwrap_or_else(|| UNKNOWN.to_string())
}

fn line(out: &mut String, label: &str, value: Option<String>) {
    let _ = writeln!(out, "  {label}:{}", or_unknown(value));
}

/// 生成纯文本配置单。
pub fn to_text(info: &HardwareInfo) -> String {
    let mut o = String::new();

    if let Some(c) = &info.computer {
        let name = [c.manufacturer.clone(), c.model.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(o, "【整机】{name}");
    }

    o.push_str("【处理器】\n");
    match &info.cpu {
        Some(c) => {
            line(&mut o, "型号", c.name.clone());
            line(&mut o, "厂商", c.vendor.clone());
            line(
                &mut o,
                "核心 / 线程",
                match (c.cores, c.threads) {
                    (Some(a), Some(b)) => Some(format!("{a} 核 / {b} 线程")),
                    (None, Some(b)) => Some(format!("未知 / {b} 线程")),
                    (Some(a), None) => Some(format!("{a} 核 / 未知")),
                    (None, None) => None,
                },
            );
            line(&mut o, "基础频率", c.base_mhz.map(mhz));
            line(&mut o, "最大频率", c.max_mhz.map(mhz));
            line(
                &mut o,
                "缓存",
                (!c.caches.is_empty()).then(|| {
                    c.caches
                        .iter()
                        .map(|k| format!("L{} {} {} × {}", k.level, k.kind, k.count, kb(k.size_kb)))
                        .collect::<Vec<_>>()
                        .join(",")
                }),
            );
            line(
                &mut o,
                "指令集",
                (!c.features.is_empty()).then(|| c.features.join(" ")),
            );
            line(&mut o, "插槽", c.socket.clone());
        }
        None => line(&mut o, "型号", None),
    }

    o.push_str("【主板】\n");
    match &info.motherboard {
        Some(b) => {
            line(&mut o, "厂商", b.manufacturer.clone());
            line(&mut o, "型号", b.product.clone());
            line(
                &mut o,
                "BIOS",
                match (&b.bios_vendor, &b.bios_version) {
                    (Some(v), Some(ver)) => Some(format!("{v} {ver}")),
                    (v, ver) => v.clone().or(ver.clone()),
                },
            );
            line(&mut o, "BIOS 日期", b.bios_date.clone());
        }
        None => line(&mut o, "型号", None),
    }

    o.push_str("【内存】\n");
    match &info.memory {
        Some(m) => {
            line(&mut o, "总容量", m.total_bytes.map(format_binary));
            line(
                &mut o,
                "通道",
                m.channels.clone().map(|c| format!("{c}(推测)")),
            );
            for (i, md) in m.modules.iter().enumerate() {
                let mut parts = vec![
                    or_unknown(md.capacity_bytes.map(format_binary)),
                    or_unknown(md.kind.clone()),
                ];
                if let Some(c) = md.configured_mts {
                    parts.push(format!("运行 {c} MT/s"));
                }
                if let Some(r) = md.rated_mts {
                    parts.push(format!("标称 {r} MT/s"));
                }
                parts.push(or_unknown(md.manufacturer.clone()));
                if let Some(p) = &md.part_number {
                    parts.push(p.clone());
                }
                let slot = md
                    .slot
                    .clone()
                    .unwrap_or_else(|| format!("第 {} 条", i + 1));
                let _ = writeln!(o, "  {slot}:{}", parts.join(" · "));
            }
        }
        None => line(&mut o, "总容量", None),
    }

    o.push_str("【显卡】\n");
    if info.gpus.is_empty() {
        line(&mut o, "型号", None);
    }
    for g in &info.gpus {
        let _ = writeln!(
            o,
            "  {}:显存 {} · 驱动 {} · 驱动日期 {}{}",
            or_unknown(g.name.clone()),
            or_unknown(g.vram_bytes.map(format_vram)),
            or_unknown(g.driver_version.clone()),
            or_unknown(g.driver_date.clone()),
            temp_suffix(g.temperature_c),
        );
    }

    o.push_str("【硬盘】\n");
    if info.disks.is_empty() {
        line(&mut o, "型号", None);
    }
    for d in &info.disks {
        let letters = if d.letters.is_empty() {
            String::new()
        } else {
            format!("({})", d.letters.join(" "))
        };
        // 已用空间:读到才写(没分盘符的盘读不到)
        let used = d
            .used_space()
            .map(|(used, total)| {
                format!(
                    " · 已用 {} / {}",
                    format_decimal(used),
                    format_decimal(total)
                )
            })
            .unwrap_or_default();
        let _ = writeln!(
            o,
            "  {}{letters}:{} · {} · {} · {}{used}{}",
            or_unknown(d.model.clone()),
            or_unknown(d.size_bytes.map(format_decimal)),
            or_unknown(d.media.clone()),
            or_unknown(d.bus.clone()),
            or_unknown(d.health.clone()),
            temp_suffix(d.temperature_c),
        );
        if let Some(h) = &d.health_detail {
            let _ = writeln!(o, "    {}", health_text(h));
        }
    }

    o.push_str("【显示器】\n");
    if info.displays.is_empty() {
        line(&mut o, "型号", None);
    }
    for d in &info.displays {
        let res = match (d.width, d.height) {
            (Some(w), Some(h)) => Some(format!("{w}×{h}")),
            _ => None,
        };
        let made = d
            .manufactured
            .as_ref()
            .map(|m| format!(" · {m}生产"))
            .unwrap_or_default();
        let _ = writeln!(
            o,
            "  {}{}:{} · {} · {}{made}",
            or_unknown(d.name.clone()),
            if d.primary { "(主)" } else { "" },
            or_unknown(res),
            or_unknown(d.refresh_hz.map(|r| format!("{r} Hz"))),
            or_unknown(d.diagonal_inch.map(|i| format!("{i:.1} 英寸"))),
        );
    }

    o.push_str("【网卡】\n");
    if info.network.is_empty() {
        line(&mut o, "型号", None);
    }
    for n in &info.network {
        let state = match (n.connected, n.speed_mbps) {
            (true, Some(s)) if s >= 1000 && s.is_multiple_of(1000) => {
                format!("已连接 {} Gbps", s / 1000)
            }
            (true, Some(s)) if s >= 1000 => format!("已连接 {:.1} Gbps", s as f64 / 1000.0),
            (true, Some(s)) => format!("已连接 {s} Mbps"),
            (true, None) => "已连接".to_string(),
            (false, _) => "未连接".to_string(),
        };
        let _ = writeln!(o, "  {}:{state}", or_unknown(n.name.clone()));
    }

    o.push_str("【声卡】\n");
    if info.audio.is_empty() {
        line(&mut o, "型号", None);
    }
    for a in &info.audio {
        let _ = writeln!(o, "  {}", or_unknown(a.name.clone()));
    }

    o.push_str("【系统】\n");
    match &info.os {
        Some(s) => {
            line(&mut o, "版本", s.name.clone());
            line(&mut o, "功能更新", s.display_version.clone());
            line(&mut o, "内部版本", s.build.clone());
            line(&mut o, "位数", s.arch.clone());
            line(&mut o, "安装日期", s.install_date.clone());
        }
        None => line(&mut o, "版本", None),
    }

    o.push_str("【电池】\n");
    match &info.battery {
        Some(b) => {
            line(&mut o, "名称", b.name.clone());
            line(&mut o, "设计容量", b.design_mwh.map(|v| format!("{v} mWh")));
            line(&mut o, "满充容量", b.full_mwh.map(|v| format!("{v} mWh")));
            line(&mut o, "损耗", b.wear_percent.map(|v| format!("{v:.1}%")));
        }
        // 读取失败(错误里有"电池"这一节)时写未知,真没电池才写无电池
        None if info.errors.iter().any(|e| e.section == "电池") => {
            let _ = writeln!(o, "  {UNKNOWN}");
        }
        None => o.push_str("  无电池\n"),
    }

    if !info.errors.is_empty() {
        o.push_str("【读取失败】\n");
        for e in &info.errors {
            let _ = writeln!(o, "  {}:{}", e.section, e.message);
        }
    }
    let _ = writeln!(o, "\n由 炉大师 生成 · {}", info.collected_at);
    o
}

/// 硬盘健康详情一行:`通电 1234 小时 · 通电 456 次 · 累计写入 10.2 TB · 剩余寿命 97% · …`
fn health_text(h: &DiskHealth) -> String {
    let mut parts = vec![
        format!(
            "通电 {} 小时(约 {} 天)",
            h.power_on_hours,
            h.power_on_hours.saturating_add(12) / 24
        ),
        format!("通电 {} 次", h.power_cycles),
        format!("累计写入 {}", format_decimal(h.written_bytes)),
        format!("剩余寿命 {}%", h.life_left_percent),
        format!("异常断电 {} 次", h.unsafe_shutdowns),
    ];
    // 正常情况下是 0,有了才写
    if h.media_errors > 0 {
        parts.push(format!("数据错误 {} 次", h.media_errors));
    }
    if h.critical_warning != 0 {
        parts.push("硬盘报了严重警告".into());
    }
    parts.join(" · ")
}

/// 读到温度才在行尾带上 ` · 当前 45 °C`,读不到不写(核显、U 盘本来就没有,写"未知"是噪音)
fn temp_suffix(c: Option<f32>) -> String {
    c.map(|c| format!(" · 当前 {c:.0} °C")).unwrap_or_default()
}

fn mhz(v: u32) -> String {
    format!("{:.2} GHz", v as f64 / 1000.0)
}

fn kb(v: u32) -> String {
    if v >= 1024 && v.is_multiple_of(1024) {
        format!("{} MB", v / 1024)
    } else {
        format!("{v} KB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CollectError;

    /// 配置单里【电池】那一段的正文
    fn battery_section(info: &HardwareInfo) -> String {
        let text = to_text(info);
        let start = text.find("【电池】\n").unwrap() + "【电池】\n".len();
        let rest = &text[start..];
        let end = rest.find('【').or_else(|| rest.find("\n由")).unwrap();
        rest[..end].to_string()
    }

    #[test]
    fn 电池_没有电池() {
        let info = HardwareInfo::default();
        assert_eq!(battery_section(&info), "  无电池\n");
    }

    #[test]
    fn 电池_读取失败写未知() {
        let info = HardwareInfo {
            errors: vec![CollectError {
                section: "电池".into(),
                message: "读取超时".into(),
            }],
            ..Default::default()
        };
        assert_eq!(battery_section(&info), "  未知\n");
    }

    #[test]
    fn 电池_别的项失败不影响() {
        let info = HardwareInfo {
            errors: vec![CollectError {
                section: "显卡".into(),
                message: "读取超时".into(),
            }],
            ..Default::default()
        };
        assert_eq!(battery_section(&info), "  无电池\n");
    }
}
