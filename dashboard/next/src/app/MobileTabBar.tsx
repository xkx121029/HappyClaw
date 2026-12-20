import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { MOBILE_TABS, isNavActive } from "@/app/nav";
import { Badge } from "@/ui";
import { useAgents } from "@/stores/agents";
import { uiActions } from "@/stores/ui";

export function MobileTabBar() {
  const { t } = useTranslation();
  const location = useLocation();
  const { agents, activeId } = useAgents();
  const unread = agents.find((agent) => agent.agent_id === activeId)?.unread_count ?? 0;

  return (
    <nav className="hc-tabbar" aria-label={t("shell.bottomNav")}>
      {MOBILE_TABS.map((tab) => {
        const Icon = tab.icon;
        if (tab.key === "more") {
          return (
            <button
              key={tab.key}
              type="button"
              className="hc-tabbar__item"
              onClick={() => uiActions.setMobileNav(true)}
            >
              <Icon size={20} strokeWidth={1.8} />
              <span>{t(tab.labelKey)}</span>
            </button>
          );
        }
        const active = isNavActive(location.pathname, tab.path, location.search);
        return (
          <Link
            key={tab.key}
            to={tab.path}
            className="hc-tabbar__item"
            aria-current={active ? "page" : undefined}
            style={{ position: "relative" }}
          >
            <Icon size={20} strokeWidth={1.8} />
            <span>{t(tab.labelKey)}</span>
            {tab.unread && unread > 0 ? (
              <span style={{ position: "absolute", top: 6, right: "28%" }}>
                <Badge count={unread} />
              </span>
            ) : null}
          </Link>
        );
      })}
    </nav>
  );
}
