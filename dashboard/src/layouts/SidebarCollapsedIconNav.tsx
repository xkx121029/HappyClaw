import type { TFunction } from "i18next";
import { Tooltip } from "antd";
import cx from "classnames";
import { Fragment } from "react";
import { prefetchRoute } from "../routes/prefetch";
import type { NavSection } from "./sidebarNav";
import { navSectionLabel } from "./sidebarNav";
import styles from "./Sidebar.module.less";

export default function SidebarCollapsedIconNav({
  sections,
  selectedKey,
  onNavigate,
  hasUpdate,
  t,
}: {
  sections: NavSection[];
  selectedKey: string;
  onNavigate: (path: string) => void;
  hasUpdate: boolean;
  t: TFunction<"translation", undefined>;
}) {
  return (
    <div className={styles.collapsedNav}>
      {sections.map((section, sectionIndex) => {
        const groupLabel = navSectionLabel(section, t);
        const showDivider = Boolean(section.id) && sectionIndex > 0;
        return (
          <Fragment key={section.id ?? `ungrouped-${sectionIndex}`}>
            {showDivider ? (
              <div
                className={styles.collapsedNavDivider}
                role="separator"
                aria-label={groupLabel}
              />
            ) : null}
            {section.items.map((item) => {
              const active = selectedKey === item.key;
              const showUpdateBadge =
                item.key === "admin-advanced" && hasUpdate;
              const label =
                item.label ?? (item.labelKey ? t(item.labelKey) : item.key);
              const tooltip = `${groupLabel ? `${groupLabel} / ` : ""}${label}${
                showUpdateBadge
                  ? ` (${t("nav.newVersionBadge", "有新版本")})`
                  : item.badge
                  ? ` (${item.badge})`
                  : ""
              }`;
              return (
                <Tooltip
                  key={item.key}
                  title={tooltip}
                  placement="right"
                  mouseEnterDelay={0.2}
                >
                  <button
                    type="button"
                    data-glass-plain
                    className={
                      active
                        ? `${styles.collapsedNavBtn} ${styles.collapsedNavBtnActive}`
                        : styles.collapsedNavBtn
                    }
                    onClick={() => onNavigate(item.path)}
                    onMouseEnter={() => prefetchRoute(item.path)}
                    onFocus={() => prefetchRoute(item.path)}
                    aria-label={tooltip}
                    aria-current={active ? "page" : undefined}
                  >
                    {item.icon}
                    {showUpdateBadge ? (
                      <span
                        className={cx(
                          styles.navUpdateBadge,
                          styles.navUpdateBadgeCollapsed,
                        )}
                      >
                        {t("nav.newVersionBadgeShort", "新")}
                      </span>
                    ) : null}
                    {item.badge && (
                      <span
                        className={`nav-badge-new nav-badge-new--collapsed ${styles.collapsedNavBadge}`}
                      >
                        {item.badge.charAt(0).toUpperCase()}
                      </span>
                    )}
                  </button>
                </Tooltip>
              );
            })}
          </Fragment>
        );
      })}
    </div>
  );
}
