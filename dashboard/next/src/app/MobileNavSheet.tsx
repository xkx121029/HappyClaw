import { useRef } from "react";
import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { IconButton } from "@/ui";
import { useEscape, useFocusTrap, useScrollLock } from "@/lib/dom";
import { NAV_GROUPS, isNavActive } from "@/app/nav";
import { uiActions, uiStore } from "@/stores/ui";

export function MobileNavSheet() {
  const { t } = useTranslation();
  const { mobileNavOpen } = uiStore.use();
  const location = useLocation();
  const sheetRef = useRef<HTMLDivElement>(null);
  const close = () => uiActions.setMobileNav(false);

  useFocusTrap(sheetRef, mobileNavOpen);
  useScrollLock(mobileNavOpen);
  useEscape(mobileNavOpen, close);

  if (!mobileNavOpen) return null;
  return (
    <>
      <div className="hc-sheet-overlay" onPointerDown={close} />
      <div
        ref={sheetRef}
        className="hc-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={t("shell.menu")}
        tabIndex={-1}
      >
        <div className="hc-sheet__handle" />
        <div className="hc-row-between" style={{ marginBottom: 8 }}>
          <span className="hc-section-title">{t("shell.menu")}</span>
          <IconButton
            label={t("shell.closeMenu")}
            size="sm"
            icon={<X size={16} />}
            onClick={close}
          />
        </div>
        {NAV_GROUPS.map((group) => (
          <div key={group.id} style={{ marginBottom: 8 }}>
            {group.labelKey ? (
              <div className="hc-sidebar__group-label">{t(group.labelKey)}</div>
            ) : null}
            {group.items.map((item) => {
              const Icon = item.icon;
              return (
                <Link
                  key={item.key}
                  to={item.path}
                  className="hc-nav-item"
                  aria-current={
                    isNavActive(location.pathname, item.path, location.search)
                      ? "page"
                      : undefined
                  }
                  onClick={close}
                >
                  <span className="hc-nav-item__icon">
                    <Icon size={17} strokeWidth={1.8} />
                  </span>
                  <span className="hc-nav-item__label">{t(item.labelKey)}</span>
                </Link>
              );
            })}
          </div>
        ))}
      </div>
    </>
  );
}