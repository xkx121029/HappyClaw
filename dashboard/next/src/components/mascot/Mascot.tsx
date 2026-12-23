import { useEffect, useRef, useState } from "react";

import "./mascot.css";
import { useMascotAppearance } from "./appearance";
import { readRootHex, readableOn, resolveColorHex } from "./color";
import {
  GrokCharacter,
  type MascotCharacter,
  type MascotInk,
  type MascotShape,
  type MascotState,
} from "./engine";

export interface MascotProps {
  size?: number;
  shape?: MascotShape;
  color?: MascotInk;
  bodyColor?: string | null;
  eyeColor?: string | null;
  followTheme?: boolean;
  state?: MascotState;
  followPointer?: boolean;
  surface?: string;
  paused?: boolean;
  label?: string;
  className?: string;
}

function useDocumentTheme() {
  const read = () =>
    typeof document !== "undefined" &&
    document.documentElement.dataset.theme === "dark";
  const [dark, setDark] = useState(read);
  const [palette, setPalette] = useState(
    () =>
      (typeof document !== "undefined" &&
        document.documentElement.dataset.accent) ||
      "",
  );

  useEffect(() => {
    const el = document.documentElement;
    const sync = () => {
      setDark(el.dataset.theme === "dark");
      setPalette(el.dataset.accent || "");
    };
    const observer = new MutationObserver(sync);
    observer.observe(el, {
      attributes: true,
      attributeFilter: ["data-theme", "data-accent"],
    });
    sync();
    return () => observer.disconnect();
  }, []);

  return { dark, palette };
}

/** Live mascot painted by the bundled engine into an inline <svg>. */
export function Mascot({
  size = 32,
  shape: shapeProp,
  color: colorProp,
  bodyColor: bodyColorProp,
  eyeColor: eyeColorProp,
  followTheme: followThemeProp,
  state = "idle",
  followPointer = false,
  surface = "var(--hc-bg-surface)",
  paused = false,
  label,
  className,
}: MascotProps) {
  const appearance = useMascotAppearance();
  const shape = shapeProp ?? appearance.shape;
  const color = colorProp ?? appearance.color;
  const bodyColor =
    bodyColorProp !== undefined ? bodyColorProp : appearance.bodyColor;
  const eyeColor =
    eyeColorProp !== undefined ? eyeColorProp : appearance.eyeColor;
  const followTheme = followThemeProp ?? appearance.followTheme;
  const { dark: isDark, palette } = useDocumentTheme();
  const hostRef = useRef<HTMLSpanElement>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const botRef = useRef<MascotCharacter | null>(null);

  useEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    const scheme = isDark ? "dark" : "light";
    el.style.colorScheme = scheme;
    const bot = new GrokCharacter(el, {
      shape,
      color,
      state,
      scheme,
      mode: "hold",
      loginWrap: true,
      followPointer,
      eyeColor: surface,
    });
    botRef.current = bot;
    return () => {
      bot.destroy();
      botRef.current = null;
    };
    // Initial props only; later changes are synced by the effects below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    botRef.current?.setShape(shape);
  }, [shape]);

  useEffect(() => {
    const bot = botRef.current;
    if (!bot) return;
    const scheme = isDark ? "dark" : "light";
    bot.svg.style.colorScheme = scheme;
    bot.setColor(color, scheme);
    const surfaceHex = readRootHex("--hc-bg-surface", isDark ? "#14161a" : "#ffffff");
    const brandHex = readRootHex("--hc-brand", isDark ? "#f08b9a" : "#c9435c");
    if (followTheme) {
      bot.setInk("var(--hc-brand)");
    } else if (bodyColor) {
      bot.setInk(readableOn(bodyColor, surfaceHex));
    }
    if (eyeColor) {
      const bodyHex = followTheme
        ? brandHex
        : bodyColor
          ? readableOn(bodyColor, surfaceHex)
          : resolveColorHex(
              getComputedStyle(bot.svg).getPropertyValue("--fg"),
              isDark,
            ) ?? (isDark ? "#c2c2c2" : "#000000");
      bot.setEyeColor(readableOn(eyeColor, bodyHex));
    } else {
      bot.setEyeColor(surface);
    }
  }, [color, isDark, palette, bodyColor, eyeColor, followTheme, surface]);

  useEffect(() => {
    botRef.current?.setState(state, { resetEyes: true });
  }, [state]);

  useEffect(() => {
    botRef.current?.setFollowPointer(followPointer);
  }, [followPointer]);

  useEffect(() => {
    const host = hostRef.current;
    const bot = botRef.current;
    if (!host || !bot) return;
    let onScreen = true;
    const sync = () => {
      bot.setPaused(paused || !onScreen || document.hidden);
    };
    const observer = new IntersectionObserver(
      (entries) => {
        onScreen = entries.some((entry) => entry.isIntersecting);
        sync();
      },
      { threshold: 0 },
    );
    observer.observe(host);
    document.addEventListener("visibilitychange", sync);
    bot.setPaused(paused || document.hidden);
    return () => {
      observer.disconnect();
      document.removeEventListener("visibilitychange", sync);
    };
  }, [paused]);

  return (
    <span
      ref={hostRef}
      className={`hc-mascot${className ? ` ${className}` : ""}`}
      style={{ width: size, height: size }}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      <svg ref={svgRef} focusable="false" />
    </span>
  );
}

export default Mascot;
