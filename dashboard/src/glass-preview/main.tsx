/**
 * 液态玻璃材质预览页（开发用，独立 HTML 入口，不依赖后端）。
 *
 * 目的：在真实的后台界面内容上，同时比较 12 档玻璃材质、验证折射/滚动同步/
 * 点击可达性，并把每一项参数摊开供微调。参数与产品内共用同一份
 * localStorage 设置，因此这里调好的数值可以直接带到产品界面。
 */
import { useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { createRoot } from "react-dom/client";
import cx from "classnames";
import {
  Bell,
  ChevronLeft,
  Command,
  Inbox,
  Moon,
  RotateCcw,
  Search,
  Send,
  Settings,
  Sparkles,
  Square,
  Sun,
  Terminal,
  User,
} from "lucide-react";

import "../styles/theme-vars.css";
import "../styles/glass.css";
import { readStoredAppearance } from "../styles/appearanceStorage";
import styles from "./preview.module.less";
import {
  GlassLayer,
  GlassLens,
  GlassSettingsProvider,
  GLASS_PRESETS,
  GLASS_PRESET_ORDER,
  detectGlassEngine,
  presetTuning,
  useGlassSettings,
} from "../components/GlassLens";
import type {
  GlassEngine,
  GlassPreset,
  GlassPresetTuning,
} from "../components/GlassLens";

/** 样本布局：12 档全部铺在同一张折射底图上。 */
const LAYOUT: Record<
  GlassPreset,
  { style: CSSProperties; panelClass?: string }
> = {
  modal: { style: { top: 76, left: 24, width: 380, height: 178 } },
  drawer: { style: { top: 64, right: 24, width: 292, height: 322 } },
  sheet: {
    style: { top: 408, right: 24, width: 320, height: 132 },
    panelClass: styles.panelSheet,
  },
  card: { style: { top: 300, left: 24, width: 320, height: 152 } },
  composer: {
    style: { top: 486, left: 24, width: 470, height: 76 },
    panelClass: styles.panelPill,
  },
  field: {
    style: { top: 590, left: 24, width: 300, height: 46 },
    panelClass: styles.panelPill,
  },
  send: {
    style: { top: 662, left: 24, width: 300, height: 64 },
    panelClass: styles.panelPill,
  },
  chip: {
    style: { top: 752, left: 24, width: 300, height: 48 },
    panelClass: styles.panelPill,
  },
  toolbar: {
    style: { top: 828, left: 24, width: 360, height: 54 },
    panelClass: styles.panelPill,
  },
  header: {
    style: { top: 570, right: 24, width: 340, height: 54 },
    panelClass: styles.panelPill,
  },
  sidebar: {
    style: { top: 700, right: 24, width: 210, height: 190 },
  },
  toast: {
    style: { top: 960, left: 24, width: 330, height: 52 },
    panelClass: styles.panelPill,
  },
};

const FIELDS: {
  key: keyof GlassPresetTuning;
  label: string;
  min: number;
  max: number;
  step: number;
}[] = [
  { key: "alpha", label: "染色强度", min: 0, max: 0.9, step: 0.01 },
  { key: "frost", label: "磨砂 px", min: 0, max: 32, step: 1 },
  { key: "refraction", label: "折射", min: 0, max: 0.12, step: 0.001 },
  { key: "bevel", label: "倒角", min: 0, max: 0.4, step: 0.01 },
];

function useFps(): number {
  const [fps, setFps] = useState(0);
  useEffect(() => {
    let frames = 0;
    let last = performance.now();
    let raf = 0;
    const tick = (now: number) => {
      frames += 1;
      if (now - last >= 500) {
        setFps(Math.round((frames * 1000) / (now - last)));
        frames = 0;
        last = now;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);
  return fps;
}

function FpsBadge() {
  const fps = useFps();
  return <span className={styles.badge}>{fps} FPS</span>;
}

function readInitialTheme(): "light" | "dark" {
  // ?theme=light|dark 优先，方便截图核对；其次预览页自己的记忆，
  // 再其次跟随产品里选择的外观（同源 localStorage），最后跟随系统。
  const fromUrl = new URLSearchParams(window.location.search).get("theme");
  if (fromUrl === "light" || fromUrl === "dark") return fromUrl;
  const stored = window.localStorage.getItem("happyclaw-glass-preview-theme");
  if (stored === "light" || stored === "dark") return stored;
  try {
    const preference = readStoredAppearance().preference;
    if (preference === "light" || preference === "dark") return preference;
  } catch {
    /* 读取失败就按系统偏好 */
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

/**
 * 发送键的三层玻璃：
 * 底色（base）→ 抬升圆盘（raise）→ 图标盘（icon），图标最后叠上去。
 * 三层参数都由 send 档位派生，所以调一次档位三层一起变。
 */
function SendKeyPreview() {
  return (
    <GlassLayer preset="send" layer="base" className={styles.sendKey}>
      <GlassLayer preset="send" layer="raise" className={styles.sendKeyRaise}>
        <GlassLayer preset="send" layer="icon" className={styles.sendKeyIcon}>
          <Send size={15} strokeWidth={2} aria-hidden />
        </GlassLayer>
      </GlassLayer>
    </GlassLayer>
  );
}

function SampleContent({ preset }: { preset: GlassPreset }): ReactNode {
  switch (preset) {
    case "modal":
      return (
        <div className={styles.panelBody}>
          <div className={styles.modalHead}>
            <Square size={14} strokeWidth={2} aria-hidden />
            停止「研究报告助手」？
          </div>
          <p className={styles.modalText}>
            停止后正在执行的 2 个任务会被中断，会话记录与产物保留在本机。
          </p>
          <div className={styles.modalActions}>
            <button className={styles.ghostBtn} type="button">
              取消
            </button>
            <button className={styles.solidBtn} type="button">
              停止
            </button>
          </div>
        </div>
      );
    case "drawer":
      return (
        <div className={styles.panelBody}>
          <div className={styles.drawerHead}>
            <Search size={14} strokeWidth={2} aria-hidden />
            最近会话
          </div>
          <div className={styles.rowList}>
            {[
              ["周报数据核对", "09:24"],
              ["把设计稿转成组件", "昨天"],
              ["查询昨天的构建日志", "昨天"],
              ["整理会议纪要", "周一"],
              ["检查 cron 失败原因", "周一"],
            ].map(([title, meta]) => (
              <div className={styles.row} key={title}>
                <span className={styles.rowMain}>{title}</span>
                <span className={styles.rowMeta}>{meta}</span>
              </div>
            ))}
          </div>
        </div>
      );
    case "sheet":
      return (
        <div className={styles.sheetBody}>
          <span className={styles.sheetHandle} aria-hidden />
          <div className={styles.sheetTitle}>更多操作</div>
          <div className={styles.sheetActions}>
            <button className={styles.sheetAction} type="button">
              新建会话
            </button>
            <button className={styles.sheetAction} type="button">
              导出记录
            </button>
            <button className={styles.sheetAction} type="button">
              清空草稿
            </button>
          </div>
        </div>
      );
    case "card":
      return (
        <div className={styles.panelBody}>
          <div className={styles.cardTitle}>每日数据汇总</div>
          <p className={styles.cardText}>
            每天 09:00 汇总昨日会话与工具调用，推送到主页信息流。
          </p>
          <div className={styles.cardFoot}>
            <span className={styles.chip}>运行中</span>
            <span>下次 09:00</span>
          </div>
        </div>
      );
    case "composer":
      return (
        <div className={styles.composerRow}>
          <input
            className={styles.composerInput}
            placeholder="给宝发消息…（可直接输入，检查玻璃是否抢点击）"
            aria-label="输入消息"
          />
          <SendKeyPreview />
        </div>
      );
    case "field":
      return (
        <div className={styles.fieldRow}>
          <Search size={14} strokeWidth={1.9} aria-hidden />
          <input
            className={styles.fieldInput}
            placeholder="在会话里搜索…"
            aria-label="搜索会话"
          />
        </div>
      );
    case "send":
      return (
        <div className={styles.sendDemo}>
          <SendKeyPreview />
          <div className={styles.sendDemoText}>
            <span className={styles.sendDemoTitle}>三层玻璃</span>
            <span className={styles.sendDemoSub}>底色 / 圆盘 / 图标盘</span>
          </div>
        </div>
      );
    case "chip":
      return (
        <div className={styles.chipRow}>
          <span className={styles.chipIdle}>全部</span>
          <GlassLayer preset="chip" layer="base" className={styles.chipActive}>
            运行中
          </GlassLayer>
          <span className={styles.chipIdle}>已归档</span>
        </div>
      );
    case "toolbar":
      return (
        <div className={styles.toolRow}>
          <button className={styles.toolBtn} type="button" aria-label="搜索">
            <Search size={15} strokeWidth={1.8} aria-hidden />
          </button>
          <button className={styles.toolBtn} type="button" aria-label="命令">
            <Command size={15} strokeWidth={1.8} aria-hidden />
          </button>
          <button className={styles.toolBtn} type="button" aria-label="终端">
            <Terminal size={15} strokeWidth={1.8} aria-hidden />
          </button>
          <span className={styles.toolSep} />
          <button className={styles.toolBtn} type="button" aria-label="通知">
            <Bell size={15} strokeWidth={1.8} aria-hidden />
          </button>
          <span className={styles.toolLabel}>宝 · 空闲</span>
        </div>
      );
    case "header":
      return (
        <div className={styles.headerRow}>
          <button className={styles.headerBtn} type="button" aria-label="返回">
            <ChevronLeft size={16} strokeWidth={2} aria-hidden />
          </button>
          <span className={styles.headerTitle}>研究报告助手</span>
          <button className={styles.headerBtn} type="button" aria-label="设置">
            <Settings size={15} strokeWidth={1.8} aria-hidden />
          </button>
        </div>
      );
    case "sidebar":
      return (
        <div className={styles.sidebarDemo}>
          <div className={styles.sidebarRow}>
            <Inbox size={14} strokeWidth={1.8} aria-hidden />
            <span>会话</span>
          </div>
          <GlassLayer preset="chip" layer="base" className={styles.sidebarRowOn}>
            <Sparkles size={14} strokeWidth={1.8} aria-hidden />
            <span>宝</span>
          </GlassLayer>
          <div className={styles.sidebarRow}>
            <User size={14} strokeWidth={1.8} aria-hidden />
            <span>专家</span>
          </div>
          <div className={styles.sidebarRow}>
            <Settings size={14} strokeWidth={1.8} aria-hidden />
            <span>设置</span>
          </div>
        </div>
      );
    case "toast":
      return (
        <div className={styles.toastRow}>
          <Sparkles size={14} strokeWidth={2} aria-hidden />
          <span className={styles.toastText}>
            宝已完成「周报数据核对」，共 3 个步骤
          </span>
        </div>
      );
  }
}

function PreviewApp() {
  const [theme, setTheme] = useState<"light" | "dark">(readInitialTheme);
  const [selected, setSelected] = useState<GlassPreset>("composer");
  const [engine] = useState<GlassEngine>(() => detectGlassEngine());
  const [gpuLive, setGpuLive] = useState<boolean | null>(null);
  const readyRef = useRef(false);
  const { settings, effectiveEnabled, update, setTuning, resetPreset, reset } =
    useGlassSettings();

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    document.documentElement.style.colorScheme = theme;
    window.localStorage.setItem("happyclaw-glass-preview-theme", theme);
  }, [theme]);

  const handleReady = (info: { engine: GlassEngine; gpu: boolean }) => {
    if (readyRef.current) return;
    readyRef.current = true;
    setGpuLive(info.gpu);
  };

  const tuning = useMemo(
    () => presetTuning(settings, selected),
    [settings, selected],
  );

  return (
    <div className={styles.page}>
      <header className={styles.toolbar}>
        <div className={styles.brand}>
          <span className={styles.brandTitle}>液态玻璃材质预览</span>
          <span className={styles.brandSub}>
            12 档材质 · 三层发送键 · 参数与产品共用
          </span>
        </div>

        <div className={styles.metrics}>
          <span className={cx(styles.badge, styles.badgeAccent)}>
            {engine.toUpperCase()}
            {gpuLive === false ? " · CSS" : gpuLive ? " · GPU" : ""}
          </span>
          <FpsBadge />
          <span className={styles.badge}>
            α {settings.tintScale.toFixed(2)} · 磨砂{" "}
            {settings.frostScale.toFixed(2)}×
          </span>
        </div>

        <div className={styles.metrics}>
          <button
            className={cx(styles.button, effectiveEnabled && styles.buttonOn)}
            type="button"
            onClick={() => update({ enabled: !settings.enabled })}
          >
            {effectiveEnabled ? "玻璃开" : "玻璃关（现状）"}
          </button>
          <button
            className={styles.button}
            type="button"
            onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
          >
            {theme === "dark" ? (
              <Moon size={13} strokeWidth={2} aria-hidden />
            ) : (
              <Sun size={13} strokeWidth={2} aria-hidden />
            )}
            {theme === "dark" ? "深色" : "浅色"}
          </button>
        </div>
      </header>

      <div className={styles.shell}>
        <div className={styles.stage}>
          <div className={styles.hero}>
            <div className={styles.heroArt} aria-hidden>
              <span className={styles.heroLines} />
              <span className={styles.heroWord}>HappyClaw</span>
              <img className={styles.heroLogo} src="/logo_mark.svg" alt="" />
              <span className={styles.blobA} />
              <span className={styles.blobB} />
            </div>

            {GLASS_PRESET_ORDER.map((preset) => (
              <div
                key={preset}
                className={styles.sampleWrap}
                style={LAYOUT[preset].style}
              >
                <span className={styles.sampleTag}>
                  <span className={styles.sampleTagName}>
                    {GLASS_PRESETS[preset].label}
                  </span>
                  {preset} · α {presetTuning(settings, preset).alpha.toFixed(2)}
                </span>
                <GlassLens
                  preset={preset}
                  theme={theme}
                  className={cx(styles.panel, LAYOUT[preset].panelClass)}
                  onReady={handleReady}
                >
                  <SampleContent preset={preset} />
                </GlassLens>
              </div>
            ))}
          </div>

          <div className={styles.bg}>
            <div className={styles.bgHead}>
              <div>
                <h1 className={styles.bgTitle}>今天需要你处理 3 件事</h1>
                <p className={styles.bgText}>
                  上方是折射底图区，12 档材质直接叠在彩色块与字标上；这里是滚动内容，
                  用来检查玻璃随页面滚动时的同步表现。
                </p>
              </div>
            </div>

            <div className={styles.statRow}>
              {[
                ["本周会话", "38"],
                ["待办", "3"],
                ["已用 token", "1.24M"],
              ].map(([label, value]) => (
                <div className={styles.stat} key={label}>
                  <div className={styles.statLabel}>{label}</div>
                  <div className={styles.statValue}>{value}</div>
                </div>
              ))}
            </div>

            <div className={styles.feed}>
              {[
                ["周报数据核对已完成，等待确认", "09:41"],
                ["研究助手需要你回答一个问题", "09:12"],
                ["手机端请求配对", "08:57"],
                ["每日数据汇总已排程", "08:00"],
                ["知识库同步完成 128 个文件", "昨天"],
                ["终端会话已断开（空闲 30 分钟）", "昨天"],
              ].map(([text, time]) => (
                <div className={styles.feedItem} key={text}>
                  <span className={styles.feedDot}>
                    <Sparkles size={11} strokeWidth={2} aria-hidden />
                  </span>
                  <span className={styles.feedMain}>{text}</span>
                  <span className={styles.feedTime}>{time}</span>
                </div>
              ))}
            </div>
          </div>
        </div>

        <aside className={styles.tune}>
          <div className={styles.tuneTitle}>
            <span>全局参数</span>
            <button className={styles.button} type="button" onClick={reset}>
              <RotateCcw size={12} strokeWidth={2} aria-hidden />
              重置
            </button>
          </div>

          <label className={styles.tuneRow}>
            <span>透明度</span>
            <input
              className={styles.range}
              type="range"
              min={0.3}
              max={1.5}
              step={0.05}
              value={settings.tintScale}
              onChange={(event) =>
                update({ tintScale: Number(event.target.value) })
              }
            />
            <span className={styles.tuneValue}>
              {settings.tintScale.toFixed(2)}
            </span>
          </label>

          <label className={styles.tuneRow}>
            <span>全局磨砂</span>
            <input
              className={styles.range}
              type="range"
              min={0.5}
              max={2}
              step={0.05}
              value={settings.frostScale}
              onChange={(event) =>
                update({ frostScale: Number(event.target.value) })
              }
            />
            <span className={styles.tuneValue}>
              {settings.frostScale.toFixed(2)}
            </span>
          </label>

          <div className={styles.tuneDivider} />

          <div className={styles.tuneTitle}>
            <span>单档参数</span>
            <button
              className={styles.button}
              type="button"
              onClick={() => resetPreset(selected)}
            >
              恢复此档
            </button>
          </div>

          <div className={styles.tuneSelect}>
            {GLASS_PRESET_ORDER.map((preset) => (
              <button
                key={preset}
                className={cx(
                  styles.tuneTab,
                  preset === selected && styles.tuneTabOn,
                )}
                type="button"
                onClick={() => setSelected(preset)}
              >
                {GLASS_PRESETS[preset].label}
              </button>
            ))}
          </div>

          {FIELDS.map((field) => (
            <label className={styles.tuneRow} key={field.key}>
              <span>{field.label}</span>
              <input
                className={styles.range}
                type="range"
                min={field.min}
                max={field.max}
                step={field.step}
                value={tuning[field.key]}
                onChange={(event) =>
                  setTuning(selected, {
                    [field.key]: Number(event.target.value),
                  })
                }
              />
              <span className={styles.tuneValue}>
                {tuning[field.key].toFixed(field.step < 0.01 ? 3 : 2)}
              </span>
            </label>
          ))}

          <p className={styles.tuneRationale}>
            {GLASS_PRESETS[selected].rationale}
          </p>
          <p className={styles.tuneRationale}>
            参数保存在本机 localStorage，产品界面读同一份设置。
          </p>
        </aside>
      </div>
    </div>
  );
}

createRoot(document.getElementById("glass-preview-root")!).render(
  <GlassSettingsProvider>
    <PreviewApp />
  </GlassSettingsProvider>,
);
