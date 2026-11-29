import type { ReactNode } from "react";
import { Segmented, Typography } from "antd";
import AgentSelector from "../components/AgentSelector";
import RemoteDisconnectBanner from "../components/RemoteDisconnectBanner";
import { useAgent } from "../context/AgentContext";
import { useIsMobile } from "../hooks/useIsMobile";
import {
  titleRowEndPadding,
  DESKTOP_NO_DRAG_CLASS,
} from "../utils/desktopChrome";
import styles from "./PageShell.module.less";

const { Title, Text } = Typography;

/** One option for URL-synced path tabs (Workbench / Personalization). */
export interface PathTabOption {
  value: string;
  label: string;
  icon: ReactNode;
}

export interface PathTabsConfig {
  value: string;
  options: PathTabOption[];
  onChange: (value: string | number) => void;
}

interface PageShellProps {
  title: string;
  subtitle?: string;
  /** Right-aligned action buttons shown alongside the title. */
  actions?: React.ReactNode;
  /**
   * The single thing this page exists to do. Rendered at `primary` weight in
   * the title row so no page has to invent its own emphasis; pages that only
   * read data can omit it.
   */
  primaryAction?: React.ReactNode;
  /**
   * Path tabs shared by Workbench / Personalization:
   * desktop → title-row actions; mobile → full-width bar above content.
   */
  pathTabs?: PathTabsConfig;
  /** Render agent picker below the title row, outside the scrollable content card. */
  agentScoped?: boolean;
  /** Include team hosts in the agent picker (memory / channels). */
  showTeams?: boolean;
  /** When true, the content area does not scroll; children fill remaining height. */
  fill?: boolean;
  children: React.ReactNode;
}

function PathTabsSegmented({
  pathTabs,
  isMobile,
}: {
  pathTabs: PathTabsConfig;
  isMobile: boolean;
}) {
  return (
    <Segmented
      size={isMobile ? "small" : "middle"}
      value={pathTabs.value}
      block={isMobile}
      className={isMobile ? styles.pathTabsMobileSegmented : undefined}
      onChange={pathTabs.onChange}
      options={pathTabs.options.map((opt) => ({
        value: opt.value,
        label: isMobile ? (
          opt.label
        ) : (
          <span className={styles.pathTabLabel}>
            {opt.icon}
            {opt.label}
          </span>
        ),
      }))}
    />
  );
}

/**
 * Universal page wrapper for every non-fullscreen, non-Chat page.
 *
 * Visual contract (all values come from the design tokens so they cannot drift
 * from antd's own scale):
 *  - Title row: `--fn-text-xl` / semibold, fixed (does not scroll)
 *  - Subtitle: `--fn-text-xs` / secondary colour, `--fn-space-2xs` below title
 *  - Optional agent bar (`agentScoped`): below title, outside content card
 *  - Content: bg-container, `--fn-space-xl` padding, `--fn-radius-md`
 *  - Only the content area scrolls internally
 *  - `primaryAction`: the page's one main action, right-aligned before `actions`
 *  - `pathTabs`: desktop in title row; mobile full-width bar in content
 *
 * Tabbed helpers: `PageShell.FillTabs` (Ant Tabs) and `PageShell.Tabbed`
 * (custom tab bar) pin the tab chrome and scroll only the body on desktop.
 */
function PageShell({
  title,
  subtitle,
  actions,
  primaryAction,
  pathTabs,
  agentScoped,
  showTeams,
  fill,
  children,
}: PageShellProps) {
  const isMobile = useIsMobile();
  const { activeAgent } = useAgent();
  const outerPad = isMobile ? 12 : 32;
  const outerPadTop = isMobile ? 12 : 24;
  const contentPad = isMobile ? 12 : 24;
  /** Fill layout, or mobile path-tabs that must stay pinned above the body. */
  const pinBody = Boolean(fill || (isMobile && pathTabs));
  /**
   * iOS PWA home-indicator band. When the content area scrolls, the inset
   * belongs at the end of the scrollport so it is only spent once the user
   * reaches the bottom; a fixed outer pad would waste it on every screen.
   * Pinned bodies cannot scroll clear of the indicator, so they keep it
   * outside the card.
   */
  const safeBottom = "env(safe-area-inset-bottom, 0px)";
  const outerPadBottom = pinBody
    ? `calc(${outerPad}px + ${safeBottom})`
    : `${outerPad}px`;

  const titleActions = (
    <>
      {!isMobile && pathTabs && (
        <PathTabsSegmented pathTabs={pathTabs} isMobile={false} />
      )}
      {primaryAction}
      {actions}
    </>
  );

  return (
    <div
      className={styles.shell}
      style={{
        padding: `${outerPadTop}px ${outerPad}px ${outerPadBottom}`,
      }}
    >
      {/* Title row — fixed, never scrolls */}
      <div
        className={styles.titleRow}
        style={{
          marginBottom: agentScoped
            ? "var(--fn-space-sm)"
            : "var(--fn-space-xl)",
          paddingRight: titleRowEndPadding(outerPad),
        }}
      >
        <div className={styles.titleBlock}>
          <Title level={4} className={styles.title}>
            {title}
          </Title>
          {subtitle && (
            <Text type="secondary" className={styles.subtitle}>
              {subtitle}
            </Text>
          )}
        </div>
        {titleActions && <div className={styles.titleActions}>{titleActions}</div>}
      </div>

      {agentScoped && (
        <div className={styles.agentBar}>
          <AgentSelector showTeams={showTeams} />
        </div>
      )}

      {/* Content — scrolls internally. Tighter side padding on mobile so
         tabbed pages get more usable horizontal space. Path tabs on mobile
         pin above the body (same chrome as Workbench / Personalization). */}
      <div
        className={DESKTOP_NO_DRAG_CLASS}
        style={{
          flex: 1,
          // 玻璃开启时走 --hc-surface-page（card 档位），关闭时回落实色。
          background:
            "var(--hc-surface-page, var(--fn-bg-container, var(--fn-bg-elevated)))",
          backdropFilter: "var(--hc-surface-page-filter, none)",
          WebkitBackdropFilter: "var(--hc-surface-page-filter, none)",
          boxShadow: "inset 0 0 0 1px var(--hc-surface-page-border, transparent)",
          borderRadius: "var(--fn-radius-md)",
          padding: contentPad,
          paddingBottom: pinBody
            ? contentPad
            : `calc(${contentPad}px + ${safeBottom})`,
          // Mobile: never create a page-level horizontal scrollbar; wide
          // tables scroll via antd scroll.x inside their own wrapper.
          overflowX: pinBody || isMobile ? "hidden" : "auto",
          overflowY: pinBody ? "hidden" : "auto",
          minHeight: 0,
          minWidth: 0,
          display: pinBody ? "flex" : undefined,
          flexDirection: pinBody ? "column" : undefined,
        }}
      >
        {isMobile && pathTabs && (
          <div className={styles.pathTabsMobile}>
            <PathTabsSegmented pathTabs={pathTabs} isMobile />
          </div>
        )}
        {agentScoped && activeAgent?.bridge_disconnected ? (
          <RemoteDisconnectBanner
            connectionName={activeAgent.bridge_connection_name}
            inbound={Boolean(activeAgent.bridge_inbound)}
          />
        ) : null}
        {children}
      </div>
    </div>
  );
}

type TabbedShellProps = Omit<PageShellProps, "fill" | "children"> & {
  children: ReactNode;
};

/** Ant Design Tabs: pin nav, scroll only the active pane (desktop). */
function PageShellFillTabs({ children, ...shell }: TabbedShellProps) {
  const isMobile = useIsMobile();
  return (
    <PageShell {...shell} fill={!isMobile}>
      <div className={styles.fillTabs}>{children}</div>
    </PageShell>
  );
}

type PageShellTabbedProps = TabbedShellProps & {
  /** Custom tab bar rendered above the scrollable body. */
  tabBar: ReactNode;
};

/** Custom tab bar + scrollable body (desktop pins the bar). */
function PageShellTabbed({ tabBar, children, ...shell }: PageShellTabbedProps) {
  const isMobile = useIsMobile();
  return (
    <PageShell {...shell} fill={!isMobile}>
      <div className={styles.tabbed}>
        {tabBar}
        <div className={styles.tabbedBody}>{children}</div>
      </div>
    </PageShell>
  );
}

PageShell.FillTabs = PageShellFillTabs;
PageShell.Tabbed = PageShellTabbed;

export default PageShell;
export { styles as pageShellStyles };
export type { PageShellProps };
