import { useEffect, useRef, useState, type CSSProperties } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import cx from "classnames";

import { MobileIcon, type MobileIconName } from "./MobileIcon";
import { TAB_ITEMS, activeTabKey } from "../mobileNav";

const ICONS: Record<string, MobileIconName> = {
  home: "home",
  quick: "zap",
  chat: "chat",
  bao: "bao",
  experts: "experts",
  more: "more",
};

/** How long the thumb keeps its "liquid" squash after a tab change. */
const THUMB_MOVE_MS = 420;

export function MobileTabBar() {
  const navigate = useNavigate();
  const location = useLocation();
  const { t } = useTranslation();
  const active = activeTabKey(location.pathname);
  const activeIndex = Math.max(
    0,
    TAB_ITEMS.findIndex((item) => item.key === active),
  );
  const [moving, setMoving] = useState(false);
  const previousIndex = useRef(activeIndex);

  // The glass thumb slides between cells; ``is-moving`` adds a short squash so
  // the pill reads as liquid instead of a flat translate.
  useEffect(() => {
    if (previousIndex.current === activeIndex) return;
    previousIndex.current = activeIndex;
    setMoving(true);
    const timer = window.setTimeout(() => setMoving(false), THUMB_MOVE_MS);
    return () => window.clearTimeout(timer);
  }, [activeIndex]);

  return (
    <nav
      className={cx("m-tabbar", moving && "is-moving")}
      data-testid="m-tabbar"
      aria-label={t("mobile.tabs.mainNav", "主导航")}
      style={
        {
          gridTemplateColumns: `repeat(${TAB_ITEMS.length}, 1fr)`,
          "--m-tab-index": activeIndex,
          "--m-tab-count": TAB_ITEMS.length,
        } as CSSProperties
      }
    >
      <span className="m-tab-thumb" aria-hidden>
        <span className="m-tab-thumb-glass" />
      </span>
      {TAB_ITEMS.map((item) => {
        const isActive = active === item.key;
        return (
          <button
            key={item.key}
            type="button"
            className={cx("m-tab", isActive && "is-active")}
            aria-current={isActive ? "page" : undefined}
            onClick={() => {
              if (isActive) {
                document
                  .querySelector(".m-page-scroll")
                  ?.scrollTo({ top: 0, behavior: "smooth" });
                return;
              }
              navigate(item.path);
            }}
          >
            <span className="m-tab-inner">
              <MobileIcon name={ICONS[item.key]} size={23} />
              <span>{t(item.labelKey, item.label)}</span>
            </span>
          </button>
        );
      })}
    </nav>
  );
}
