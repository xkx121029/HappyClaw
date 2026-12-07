/**
 * 玻璃材质设置面板。
 *
 * 只调视觉参数，不涉及后端：改动写入本机 localStorage，并立刻作用到
 * liquidGL（重建透镜）与 CSS 叠层（改写根变量）两套渲染器。
 */
import { useState } from "react";
import { Button, Select, Slider, Switch } from "antd";
import { useTranslation } from "react-i18next";

import styles from "./GlassSettingsPanel.module.less";
import type { GlassPreset } from "./presets";
import { GLASS_PRESETS } from "./presets";
import { useGlassSettings } from "./GlassSettingsContext";
import { detectGlassEngine } from "./engine";
import {
  GLASS_BACKGROUND_ORDER,
  glassBackgroundPreview,
  GLASS_PRESET_ORDER,
  presetTuning,
  type GlassBackground,
  type GlassEnginePreference,
} from "./settings";

interface GlassSettingsPanelProps {
  className?: string;
}

interface RowProps {
  label: string;
  value: string;
  hint?: string;
  children: React.ReactNode;
}

function Row({ label, value, hint, children }: RowProps) {
  return (
    <div className={styles.row}>
      <div className={styles.rowHead}>
        <span>{label}</span>
        <span className={styles.value}>{value}</span>
      </div>
      {children}
      {hint ? <span className={styles.sub}>{hint}</span> : null}
    </div>
  );
}

export function GlassSettingsPanel({ className }: GlassSettingsPanelProps) {
  const { t } = useTranslation();
  const { settings, effectiveEnabled, update, setTuning, resetPreset, reset } =
    useGlassSettings();
  const [preset, setPreset] = useState<GlassPreset>("composer");

  const tuning = presetTuning(settings, preset);
  const detected = detectGlassEngine();

  const presetOptions = GLASS_PRESET_ORDER.map((key) => ({
    value: key,
    label: t(`account.glassSurfaceNames.${key}`, GLASS_PRESETS[key].label),
  }));

  const engineOptions: { value: GlassEnginePreference; label: string }[] = [
    {
      value: "auto",
      label: t("account.glassEngineAuto", "自动"),
    },
    { value: "webgpu", label: "WebGPU" },
    { value: "webgl2", label: "WebGL2" },
    { value: "webgl", label: "WebGL1" },
    {
      value: "css",
      label: t("account.glassEngineCss", "CSS（兼容）"),
    },
  ];

  return (
    <div className={className ? `${styles.panel} ${className}` : styles.panel}>
      <div className={styles.headRow}>
        <div className={styles.headText}>
          <span className={styles.title}>
            {t("account.glassTitle", "液态玻璃")}
          </span>
          <p className={styles.hint}>
            {t(
              "account.glassHint",
              "参数同时作用于输入栏、发送键、弹层、抽屉与侧栏；关闭后全部回退为实色。",
            )}
          </p>
          {/* 系统「降低透明度」只降级渲染，不改用户开关；不说明的话开关开着却没效果。 */}
          {settings.enabled && !effectiveEnabled ? (
            <p className={styles.sub} role="status">
              {t(
                "account.glassReducedTransparency",
                "系统已要求降低透明度，玻璃暂时关闭；开关本身保持不变。",
              )}
            </p>
          ) : null}
        </div>
        <Switch
          checked={settings.enabled}
          onChange={(checked) => update({ enabled: checked })}
          aria-label={t("account.glassEnable", "启用液态玻璃")}
        />
      </div>

      <Row
        label={t("account.glassBackground", "玻璃背景")}
        value={t(
          `account.glassBackgroundNames.${settings.background}`,
          settings.background,
        )}
        hint={t(
          "account.glassBackgroundHint",
          "玻璃需要后面有景物才透得出来；纯色底上只是一层淡膜。",
        )}
      >
        <div className={styles.swatchRow}>
          {GLASS_BACKGROUND_ORDER.map((key) => (
            <button
              key={key}
              type="button"
              className={
                settings.background === key
                  ? `${styles.swatchBtn} ${styles.swatchActive}`
                  : styles.swatchBtn
              }
              style={{
                backgroundImage: glassBackgroundPreview(key),
                backgroundColor: "var(--fn-bg-container)",
              }}
              aria-pressed={settings.background === key}
              aria-label={t(`account.glassBackgroundNames.${key}`, key)}
              title={t(`account.glassBackgroundNames.${key}`, key)}
              disabled={!settings.enabled}
              onClick={() => update({ background: key as GlassBackground })}
            />
          ))}
        </div>
      </Row>

      <Row
        label={t("account.glassTransparency", "透明度")}
        value={settings.tintScale.toFixed(2)}
        hint={t(
          "account.glassTransparencyHint",
          "向左更透、向右更实；过透会牺牲正文可读性。",
        )}
      >
        <Slider
          className={styles.slider}
          min={0.3}
          max={1.5}
          step={0.05}
          value={settings.tintScale}
          onChange={(value) => update({ tintScale: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassFrost", "全局磨砂")}
        value={`${settings.frostScale.toFixed(2)}×`}
        hint={t(
          "account.glassFrostHint",
          "磨砂越强，玻璃后的内容越不干扰阅读，但细节也越少。",
        )}
      >
        <Slider
          className={styles.slider}
          min={0.5}
          max={2}
          step={0.05}
          value={settings.frostScale}
          onChange={(value) => update({ frostScale: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassSurface", "调节表面")}
        value={t(`account.glassSurfaceNames.${preset}`, preset)}
      >
        <div className={styles.presetRow}>
          <Select
            size="small"
            value={preset}
            options={presetOptions}
            onChange={(value) => setPreset(value as GlassPreset)}
            popupMatchSelectWidth={false}
            className={styles.select}
          />
          <Button size="small" onClick={() => resetPreset(preset)}>
            {t("account.glassResetOne", "恢复此档")}
          </Button>
        </div>
      </Row>

      <Row
        label={t("account.glassAlpha", "染色强度")}
        value={tuning.alpha.toFixed(2)}
        hint={t(
          "account.glassAlphaHint",
          "深色模式会按该档位的比例自动降到约 60%，不需要分别调两套。",
        )}
      >
        <Slider
          className={styles.slider}
          min={0}
          max={0.9}
          step={0.01}
          value={tuning.alpha}
          onChange={(value) => setTuning(preset, { alpha: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassFrostPerSurface", "表面磨砂")}
        value={`${Math.round(tuning.frost)}px`}
      >
        <Slider
          className={styles.slider}
          min={0}
          max={32}
          step={1}
          value={tuning.frost}
          onChange={(value) => setTuning(preset, { frost: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassRefraction", "折射")}
        value={tuning.refraction.toFixed(3)}
      >
        <Slider
          className={styles.slider}
          min={0}
          max={0.12}
          step={0.001}
          value={tuning.refraction}
          onChange={(value) => setTuning(preset, { refraction: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassBevel", "倒角")}
        value={tuning.bevel.toFixed(2)}
      >
        <Slider
          className={styles.slider}
          min={0}
          max={0.4}
          step={0.01}
          value={tuning.bevel}
          onChange={(value) => setTuning(preset, { bevel: value })}
          disabled={!settings.enabled}
        />
      </Row>

      <Row
        label={t("account.glassEngine", "渲染后端")}
        value={detected.toUpperCase()}
        hint={t(
          "account.glassEngineHint",
          "自动会依次尝试 WebGPU → WebGL2 → WebGL；CSS 模式不建画布，只保留叠层玻璃。",
        )}
      >
        <Select
          size="small"
          value={settings.engine}
          options={engineOptions}
          onChange={(value) =>
            update({ engine: value as GlassEnginePreference })
          }
          className={styles.selectFull}
        />
      </Row>

      <div className={styles.footerRow}>
        <span>
          {t(
            "account.glassSaveLocalHint",
            "只保存在本机浏览器，全站立即生效。",
          )}
        </span>
        <Button size="small" onClick={reset}>
          {t("account.glassResetAll", "全部恢复默认")}
        </Button>
      </div>
    </div>
  );
}

export default GlassSettingsPanel;
