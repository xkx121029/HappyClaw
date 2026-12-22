import { useRef, useState } from "react";
import { useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Menu, Moon, Palette, Search, Sun } from "lucide-react";
import { cx } from "@/lib/cx";
import { IconButton, Popover, Segmented, Select } from "@/ui";
import { titleKeyForPath } from "@/app/nav";
import { setLocale, currentLocale } from "@/i18n";
import { useAgents, setActiveAgent } from "@/stores/agents";
import { uiActions, uiStore } from "@/stores/ui";
import {
  ACCENTS,
  resolveMode,
  themeActions,
  themeStore,
  type AccentName,
  type FontScale,
  type MotionPreference,
  type RadiusScale,
  type ThemePreference,
} from "@/stores/theme";

export function TopBar() {
  const { t } = useTranslation();
  const location = useLocation();
  const theme = themeStore.use();
  const { agents, activeId } = useAgents();
  const { commandOpen } = uiStore.use();
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const paletteRef = useRef<HTMLButtonElement>(null);
  const mode = resolveMode(theme.preference);

  return (
    <header className="hc-topbar">
      <IconButton
        label={t("shell.menu")}
        className="hc-mobile-only"
        icon={<Menu size={18} />}
        onClick={() => uiActions.setMobileNav(true)}
      />
      <div className="hc-topbar__title">{t(titleKeyForPath(location.pathname))}</div>

      <div className="hc-grow" />

      <button
        type="button"
        className="hc-topbar__search"
        onClick={() => uiActions.setCommandOpen(true)}
        aria-label={t("shell.search")}
        aria-expanded={commandOpen}
      >
        <Search size={14} />
        <span className="hc-truncate">{t("shell.search")}</span>
        <span className="hc-kbd" style={{ marginLeft: "auto" }}>
          ⌘K
        </span>
      </button>

      {agents.length > 1 ? (
        <Select
          aria-label={t("nav.experts")}
          size="sm"
          value={activeId ?? ""}
          onChange={(event) => setActiveAgent(event.target.value || null)}
          options={agents.map((agent) => ({ value: agent.agent_id, label: agent.name }))}
          style={{ width: 150 }}
        />
      ) : null}

      <IconButton
        label={t("shell.toggleTheme")}
        icon={mode === "dark" ? <Sun size={17} /> : <Moon size={17} />}
        onClick={() => themeActions.toggle()}
      />

      <IconButton
        ref={paletteRef}
        label={t("shell.appearance")}
        icon={<Palette size={17} />}
        active={appearanceOpen}
        onClick={() => setAppearanceOpen((open) => !open)}
      />

      <Popover
        open={appearanceOpen}
        onClose={() => setAppearanceOpen(false)}
        anchorRef={paletteRef}
        placement="bottom-end"
        width={288}
      >
        <div className="hc-stack" style={{ padding: 8 }}>
          <div className="hc-section-title">{t("shell.appearance")}</div>

          <Segmented
            ariaLabel={t("shell.appearance")}
            value={theme.preference}
            onChange={(value) => themeActions.setPreference(value as ThemePreference)}
            options={[
              { value: "light", label: t("shell.light") },
              { value: "dark", label: t("shell.dark") },
              { value: "system", label: t("shell.system") },
            ]}
          />

          <div className="hc-section-title" style={{ marginTop: 4 }}>
            {t("shell.accent")}
          </div>
          <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
            {ACCENTS.map((accent) => (
              <button
                key={accent.value}
                type="button"
                aria-label={t(accent.labelKey)}
                aria-pressed={theme.accent === accent.value}
                onClick={() => themeActions.setAccent(accent.value as AccentName)}
                style={{
                  width: 24,
                  height: 24,
                  borderRadius: 999,
                  background: accent.swatch,
                  border:
                    theme.accent === accent.value
                      ? "2px solid var(--hc-text-1)"
                      : "2px solid transparent",
                  boxShadow: "var(--hc-shadow-1)",
                }}
              />
            ))}
          </div>

          <div className="hc-section-title" style={{ marginTop: 4 }}>
            {t("shell.radius")}
          </div>
          <Segmented
            ariaLabel={t("shell.radius")}
            value={theme.radius}
            onChange={(value) => themeActions.setRadius(value as RadiusScale)}
            options={[
              { value: "sharp", label: t("shell.sharp") },
              { value: "default", label: t("shell.default") },
              { value: "round", label: t("shell.round") },
            ]}
          />

          <div className="hc-section-title" style={{ marginTop: 4 }}>
            {t("shell.fontScale")}
          </div>
          <Segmented
            ariaLabel={t("shell.fontScale")}
            value={theme.fontScale}
            onChange={(value) => themeActions.setFontScale(value as FontScale)}
            options={[
              { value: "compact", label: t("shell.compact") },
              { value: "default", label: t("shell.default") },
              { value: "large", label: t("shell.large") },
            ]}
          />

          <div className="hc-section-title" style={{ marginTop: 4 }}>
            {t("shell.motion")}
          </div>
          <Segmented
            ariaLabel={t("shell.motion")}
            value={theme.motion}
            onChange={(value) => themeActions.setMotion(value as MotionPreference)}
            options={[
              { value: "full", label: t("shell.motionFull") },
              { value: "reduced", label: t("shell.motionReduced") },
            ]}
          />

          <div className="hc-section-title" style={{ marginTop: 4 }}>
            {t("common.language")}
          </div>
          <Segmented
            ariaLabel={t("common.language")}
            value={currentLocale()}
            onChange={(value) => setLocale(value === "en" ? "en" : "zh")}
            options={[
              { value: "zh", label: t("common.localeZh") },
              { value: "en", label: "English" },
            ]}
          />

          <button
            type="button"
            className={cx("hc-menu-item")}
            onClick={() => themeActions.reset()}
            style={{ marginTop: 4 }}
          >
            {t("shell.resetAppearance")}
          </button>
        </div>
      </Popover>
    </header>
  );
}
