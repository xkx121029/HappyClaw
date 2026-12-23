import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Mascot, type MascotAppearance } from "@/components/mascot";
import { MASCOT_INKS, MASCOT_SHAPES, type MascotInk, type MascotShape } from "@/components/mascot/engine";
import {
  MIN_CONTRAST,
  contrastRatio,
  normalizeHex,
  readableOn,
  readRootHex,
} from "@/components/mascot/color";
import { Button, Input, Switch, toast } from "@/ui";
import { useBao } from "@/pages/bao/BaoContext";
import "../bao/panel.css";

const FALLBACK_BRAND = "#c9435c";
const CUSTOM_PREVIEW =
  "conic-gradient(#f87171, #fbbf24, #34d399, #60a5fa, #a78bfa, #f87171)";

/**
 * User-level Bao appearance. Everything is stored in the user's preferences
 * through the same endpoint as the name, then fanned out to every mascot.
 */
export function BaoPanel() {
  const { t } = useTranslation();
  const { name, appearance, setName, setAppearance, openOnboarding } = useBao();
  const [draftName, setDraftName] = useState(name);
  const [draft, setDraft] = useState<MascotAppearance>(appearance);

  useEffect(() => setDraftName(name), [name]);
  useEffect(() => setDraft(appearance), [appearance]);

  const surfaceHex = readRootHex("--hc-bg-app", "#ffffff");
  const brandHex = readRootHex("--hc-brand", FALLBACK_BRAND);
  const effectiveBody = draft.followTheme
    ? brandHex
    : draft.bodyColor
      ? readableOn(draft.bodyColor, surfaceHex)
      : null;

  const commitName = async () => {
    const next = draftName.trim().slice(0, 12);
    if (!next) {
      setDraftName(name);
      return;
    }
    if (next === name) {
      setDraftName(next);
      return;
    }
    try {
      await setName(next);
      toast.success(t("personalization.bao.nameSaved"));
    } catch (err) {
      setDraftName(name);
      toast.error(err instanceof Error ? err.message : t("personalization.bao.saveFailed"));
    }
  };

  const persist = (patch: Parameters<typeof setAppearance>[0]) => {
    void setAppearance(patch).catch((err) => {
      setDraft(appearance);
      toast.error(err instanceof Error ? err.message : t("personalization.bao.saveFailed"));
    });
  };

  const chooseShape = (shape: MascotShape) => {
    setDraft((prev) => ({ ...prev, shape }));
    persist({ shape });
  };

  const chooseInk = (color: MascotInk) => {
    setDraft((prev) => ({ ...prev, color, bodyColor: null, followTheme: false }));
    persist({ color, body_color: null, follow_theme: false });
  };

  const chooseFollowTheme = (followTheme: boolean) => {
    setDraft((prev) => ({ ...prev, followTheme }));
    persist({ follow_theme: followTheme });
  };

  const chooseBodyColor = (value: string) => {
    const picked = normalizeHex(value);
    if (!picked) return;
    const safe = readableOn(picked, surfaceHex, MIN_CONTRAST);
    if (safe !== picked) {
      toast.info(t("personalization.bao.contrastAdjusted", { color: safe }));
    }
    setDraft((prev) => ({ ...prev, bodyColor: safe, followTheme: false }));
    persist({ body_color: safe, follow_theme: false });
  };

  const chooseEyeColor = (value: string) => {
    const picked = normalizeHex(value);
    if (!picked) return;
    const safe = effectiveBody ? readableOn(picked, effectiveBody, MIN_CONTRAST) : picked;
    if (safe !== picked) {
      toast.info(t("personalization.bao.contrastAdjusted", { color: safe }));
    }
    setDraft((prev) => ({ ...prev, eyeColor: safe }));
    persist({ eye_color: safe });
  };

  const resetEyeColor = () => {
    setDraft((prev) => ({ ...prev, eyeColor: null }));
    persist({ eye_color: null });
  };

  const bodySwatch = draft.followTheme
    ? brandHex
    : draft.bodyColor
      ? readableOn(draft.bodyColor, surfaceHex)
      : null;
  const bodyRatio = bodySwatch ? contrastRatio(bodySwatch, surfaceHex) : null;

  return (
    <div className="hc-bao-panel-wrap">
      <div className="hc-bao-panel-previewCard">
        <Mascot
          size={132}
          {...draft}
          state="idle"
          surface="var(--hc-bg-raised)"
          className="hc-bao-panel-preview"
        />
        <div className="hc-bao-panel-previewName">{draftName || name}</div>
        <p className="hc-bao-panel-previewHint">{t("personalization.bao.previewHint")}</p>
      </div>

      <div className="hc-bao-panel-controls">
        <section className="hc-bao-panel-section">
          <h3 className="hc-bao-panel-heading">{t("personalization.bao.name")}</h3>
          <Input
            value={draftName}
            maxLength={12}
            placeholder={t("bao.identity.namePlaceholder")}
            onChange={(event) => setDraftName(event.target.value)}
            onBlur={() => void commitName()}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
            }}
            className="hc-bao-panel-nameInput"
          />
          <p className="hc-bao-panel-hint">{t("personalization.bao.nameHint")}</p>
        </section>

        <section className="hc-bao-panel-section">
          <h3 className="hc-bao-panel-heading">{t("personalization.bao.shape")}</h3>
          <div className="hc-bao-panel-grid" role="radiogroup" aria-label={t("personalization.bao.shape")}>
            {MASCOT_SHAPES.map((value) => (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={draft.shape === value}
                aria-label={t(`personalization.bao.shapes.${value}`)}
                title={t(`personalization.bao.shapes.${value}`)}
                className={`hc-bao-panel-swatch${draft.shape === value ? " hc-bao-panel-swatchActive" : ""}`}
                onClick={() => chooseShape(value)}
              >
                <Mascot
                  size={40}
                  {...draft}
                  shape={value}
                  paused
                  surface="var(--hc-bg-raised)"
                />
              </button>
            ))}
          </div>
        </section>

        <section className="hc-bao-panel-section">
          <div className="hc-bao-panel-headingRow">
            <h3 className="hc-bao-panel-heading">{t("personalization.bao.bodyColor")}</h3>
            <label className="hc-bao-panel-switchRow">
              <Switch
                checked={draft.followTheme}
                onChange={chooseFollowTheme}
                label={t("personalization.bao.followTheme")}
              />
              <span>{t("personalization.bao.followTheme")}</span>
            </label>
          </div>
          <div
            className={`hc-bao-panel-grid${draft.followTheme ? " hc-bao-panel-gridMuted" : ""}`}
            role="radiogroup"
            aria-label={t("personalization.bao.bodyColor")}
          >
            {MASCOT_INKS.map((value) => {
              const active = !draft.followTheme && !draft.bodyColor && draft.color === value;
              return (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  aria-label={t(`personalization.bao.inks.${value}`)}
                  title={t(`personalization.bao.inks.${value}`)}
                  className={`hc-bao-panel-swatch hc-bao-panel-inkSwatch${active ? " hc-bao-panel-swatchActive" : ""}`}
                  disabled={draft.followTheme}
                  onClick={() => chooseInk(value)}
                >
                  <Mascot
                    size={32}
                    {...draft}
                    color={value}
                    bodyColor={null}
                    followTheme={false}
                    paused
                    surface="var(--hc-bg-raised)"
                  />
                </button>
              );
            })}
            <label
              className={`hc-bao-panel-swatch hc-bao-panel-inkSwatch hc-bao-panel-customSwatch${
                !draft.followTheme && draft.bodyColor ? " hc-bao-panel-swatchActive" : ""
              }`}
              aria-label={t("personalization.bao.customColor")}
              title={t("personalization.bao.customColor")}
            >
              <span
                className="hc-bao-panel-customDot"
                style={{ background: bodySwatch ?? CUSTOM_PREVIEW }}
                aria-hidden
              />
              <input
                type="color"
                disabled={draft.followTheme}
                value={bodySwatch ?? brandHex}
                onChange={(event) => chooseBodyColor(event.target.value)}
                aria-label={t("personalization.bao.customColor")}
              />
            </label>
          </div>
          {bodyRatio !== null ? (
            <p className="hc-bao-panel-hint">
              {t("personalization.bao.contrastHint", { ratio: bodyRatio.toFixed(1) })}
            </p>
          ) : (
            <p className="hc-bao-panel-hint">{t("personalization.bao.contrastFloorHint")}</p>
          )}
        </section>

        <section className="hc-bao-panel-section">
          <h3 className="hc-bao-panel-heading">{t("personalization.bao.eyeColor")}</h3>
          <div className="hc-bao-panel-grid" role="radiogroup" aria-label={t("personalization.bao.eyeColor")}>
            <button
              type="button"
              role="radio"
              aria-checked={!draft.eyeColor}
              className={`hc-bao-panel-swatch hc-bao-panel-inkSwatch hc-bao-panel-eyeDefault${
                !draft.eyeColor ? " hc-bao-panel-swatchActive" : ""
              }`}
              title={t("personalization.bao.eyeDefault")}
              onClick={resetEyeColor}
            >
              {t("personalization.bao.eyeDefault")}
            </button>
            <label
              className={`hc-bao-panel-swatch hc-bao-panel-inkSwatch hc-bao-panel-customSwatch${
                draft.eyeColor ? " hc-bao-panel-swatchActive" : ""
              }`}
              aria-label={t("personalization.bao.customColor")}
              title={t("personalization.bao.customColor")}
            >
              <span
                className="hc-bao-panel-customDot"
                style={{ background: draft.eyeColor ?? CUSTOM_PREVIEW }}
                aria-hidden
              />
              <input
                type="color"
                value={draft.eyeColor ?? brandHex}
                onChange={(event) => chooseEyeColor(event.target.value)}
                aria-label={t("personalization.bao.customColor")}
              />
            </label>
          </div>
          <p className="hc-bao-panel-hint">{t("personalization.bao.eyeHint")}</p>
        </section>

        <section className="hc-bao-panel-section">
          <h3 className="hc-bao-panel-heading">{t("personalization.bao.guideTitle")}</h3>
          <p className="hc-bao-panel-hint">{t("personalization.bao.guideHint")}</p>
          <Button onClick={openOnboarding}>{t("personalization.bao.guideOpen")}</Button>
        </section>
      </div>
    </div>
  );
}
