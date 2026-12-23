import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PanelLeftClose, PanelLeftOpen, Sparkles } from "lucide-react";
import { cx } from "@/lib/cx";
import { Badge, IconButton, Tooltip } from "@/ui";
import { NAV_GROUPS, isNavActive } from "@/app/nav";
import { prefetchPath } from "@/app/prefetch";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import { useAgents } from "@/stores/agents";
import { resolveMode, themeStore } from "@/stores/theme";
import { uiActions, uiStore } from "@/stores/ui";

export function Sidebar() {
  const { t } = useTranslation();
  const { sidebarCollapsed } = uiStore.use();
  const theme = themeStore.use();
  const { agents, activeId } = useAgents();
  const location = useLocation();
  const unread = agents.find((agent) => agent.agent_id === activeId)?.unread_count ?? 0;
  const dark = resolveMode(theme.preference) === "dark";
  const rail = useResizableWidth({
    key: "hc.sidebar.width",
    initial: 248,
    min: 180,
    max: 420,
  });

  return (
    <aside
      className={cx("hc-sidebar", sidebarCollapsed && "hc-sidebar--collapsed")}
      style={sidebarCollapsed ? undefined : { width: rail.width }}
      data-resizing={rail.dragging}
    >
      {!sidebarCollapsed ? (
        <div
          className="hc-resize hc-resize--right"
          {...rail.handleProps(1)}
          aria-label={t("shell.resize")}
        />
      ) : null}
      <Link
        to="/home"
        className="hc-sidebar__brand"
        aria-label="HappyClaw"
        onMouseEnter={() => prefetchPath("/home")}
      >
        <img
          src={sidebarCollapsed ? "/logo_mark.svg" : dark ? "/logo_horizontal_white.png" : "/logo_horizontal_dark.png"}
          alt="HappyClaw"
          className={sidebarCollapsed ? "hc-sidebar__brand-mark" : "hc-sidebar__brand-logo"}
        />
      </Link>

      <nav className="hc-sidebar__scroll" aria-label={t("shell.primaryNav")}>
        {NAV_GROUPS.map((group) => (
          <div className="hc-sidebar__group" key={group.id}>
            {group.labelKey ? (
              <div className="hc-sidebar__group-label">{t(group.labelKey)}</div>
            ) : null}
            {group.items.map((item) => {
              const Icon = item.icon;
              const active = isNavActive(location.pathname, item.path, location.search);
              const link = (
                <Link
                  to={item.path}
                  className="hc-nav-item"
                  aria-current={active ? "page" : undefined}
                  onMouseEnter={() => prefetchPath(item.path)}
                  onFocus={() => prefetchPath(item.path)}
                >
                  <span className="hc-nav-item__icon">
                    <Icon size={17} strokeWidth={1.8} />
                  </span>
                  <span className="hc-nav-item__label">{t(item.labelKey)}</span>
                  {item.unread && unread > 0 ? (
                    <span className="hc-nav-item__badge">
                      <Badge count={unread} />
                    </span>
                  ) : null}
                </Link>
              );
              return sidebarCollapsed ? (
                <Tooltip key={item.key} label={t(item.labelKey)}>
                  {link}
                </Tooltip>
              ) : (
                <div key={item.key}>{link}</div>
              );
            })}
          </div>
        ))}
      </nav>

      <div className="hc-sidebar__footer">
        <Link
          to="/solo"
          className="hc-nav-item"
          aria-current={isNavActive(location.pathname, "/solo") ? "page" : undefined}
        >
          <span className="hc-nav-item__icon">
            <Sparkles size={17} strokeWidth={1.8} />
          </span>
          <span className="hc-nav-item__label">{t("solo.title")}</span>
        </Link>
        <div style={{ display: "flex", justifyContent: sidebarCollapsed ? "center" : "flex-end" }}>
          <IconButton
            label={sidebarCollapsed ? t("nav.expand") : t("nav.collapse")}
            icon={sidebarCollapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
            onClick={() => uiActions.toggleSidebar()}
          />
        </div>
      </div>
    </aside>
  );
}
