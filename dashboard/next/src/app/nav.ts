import {
  ArrowRightLeft,
  BarChart3,
  BookOpen,
  Bot,
  CalendarClock,
  Cpu,
  HardDrive,
  Home,
  Info,
  MessageSquare,
  Monitor,
  MonitorSmartphone,
  Network,
  Package,
  Plug,
  Puzzle,
  Settings,
  Shield,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Terminal,
  Users,
  Waypoints,
  Zap,
  type LucideIcon,
} from "lucide-react";

export interface NavItem {
  key: string;
  path: string;
  labelKey: string;
  icon: LucideIcon;
  /** Show the active agent's unread badge. */
  unread?: boolean;
}

export interface NavGroup {
  id: string;
  labelKey?: string;
  items: NavItem[];
}

/**
 * Paths mirror the legacy dashboard so bookmarks, deep links and the mobile
 * app keep working after the rewrite.
 */
export const NAV_GROUPS: NavGroup[] = [
  {
    id: "main",
    items: [
      { key: "home", path: "/home", labelKey: "nav.home", icon: Home },
      { key: "chat", path: "/chat", labelKey: "nav.chat", icon: MessageSquare, unread: true },
      { key: "quick-chat", path: "/chat?quick=1", labelKey: "nav.quickChat", icon: Zap },
      { key: "experts", path: "/experts", labelKey: "nav.experts", icon: Users },
      { key: "tasks", path: "/tasks", labelKey: "nav.tasks", icon: CalendarClock },
    ],
  },
  {
    id: "settings",
    labelKey: "nav.settings",
    items: [
      {
        key: "personalization",
        path: "/personalization/skills",
        labelKey: "nav.personalization",
        icon: SlidersHorizontal,
      },
      {
        key: "channels",
        path: "/personalization/channels",
        labelKey: "nav.channels",
        icon: Waypoints,
      },
      { key: "models", path: "/admin/models", labelKey: "nav.models", icon: Cpu },
      { key: "token-usage", path: "/token-usage", labelKey: "nav.tokenUsage", icon: BarChart3 },
    ],
  },
  {
    id: "mobile",
    labelKey: "nav.mobileSection",
    items: [
      {
        key: "mobile-sessions",
        path: "/mobile/sessions",
        labelKey: "nav.mobileSessions",
        icon: Smartphone,
      },
      {
        key: "mobile-control",
        path: "/mobile/control",
        labelKey: "nav.mobileControl",
        icon: MonitorSmartphone,
      },
      { key: "mobile-info", path: "/mobile/info", labelKey: "nav.mobileInfo", icon: Info },
    ],
  },
  {
    id: "resources",
    labelKey: "nav.resourcesSection",
    items: [
      { key: "connectors", path: "/connectors", labelKey: "nav.connectors", icon: Plug },
      { key: "skills", path: "/skill-packages", labelKey: "nav.skillPackages", icon: Package },
      {
        key: "knowledge",
        path: "/knowledge-bases",
        labelKey: "nav.knowledgeBases",
        icon: BookOpen,
      },
      { key: "bridge", path: "/bridge", labelKey: "nav.bridge", icon: Network },
    ],
  },
  {
    id: "control",
    labelKey: "nav.control",
    items: [
      { key: "workbench", path: "/workbench", labelKey: "nav.workbench", icon: Terminal },
      {
        key: "remote-desktop",
        path: "/remote-desktop",
        labelKey: "nav.remoteDesktop",
        icon: Monitor,
      },
      { key: "acp", path: "/acp", labelKey: "nav.acp", icon: Bot },
    ],
  },
  {
    id: "admin",
    labelKey: "nav.admin",
    items: [
      {
        key: "admin-storage",
        path: "/admin/backend",
        labelKey: "nav.adminStorage",
        icon: HardDrive,
      },
      {
        key: "admin-plugins",
        path: "/admin/plugins",
        labelKey: "nav.adminPlugins",
        icon: Puzzle,
      },
      { key: "admin-security", path: "/admin/security", labelKey: "nav.security", icon: Shield },
      {
        key: "admin-evolution",
        path: "/admin/evolution",
        labelKey: "nav.evolution",
        icon: Sparkles,
      },
      {
        key: "admin-migrate",
        path: "/admin/migrate",
        labelKey: "nav.adminMigrate",
        icon: ArrowRightLeft,
      },
      {
        key: "admin-advanced",
        path: "/admin/advanced",
        labelKey: "nav.adminAdvanced",
        icon: Settings,
      },
    ],
  },
];

export const MOBILE_TABS: NavItem[] = [
  { key: "home", path: "/home", labelKey: "nav.home", icon: Home },
  { key: "chat", path: "/chat", labelKey: "nav.chat", icon: MessageSquare, unread: true },
  { key: "experts", path: "/experts", labelKey: "nav.experts", icon: Users },
  { key: "bao", path: "/bao", labelKey: "bao.title", icon: Sparkles },
  { key: "more", path: "/more", labelKey: "nav.more", icon: SlidersHorizontal },
];

export function isNavActive(pathname: string, path: string, search = ""): boolean {
  const [clean, query] = path.split("?");
  const target = clean ?? path;
  // ``/chat`` and ``/chat?quick=1`` are two entries for one route: the query
  // decides which of them owns the highlight.
  if (target === "/chat") {
    const wantsQuick = query === "quick=1";
    const isQuick = new URLSearchParams(search).get("quick") === "1";
    return pathname.startsWith("/chat") && isQuick === wantsQuick;
  }
  if (target === "/home") return pathname === "/home" || pathname === "/";
  if (target === "/experts") return pathname.startsWith("/experts");
  if (target === "/personalization/skills") return pathname.startsWith("/personalization");
  if (target === "/personalization/channels") {
    return pathname === "/personalization/channels" || pathname === "/channels";
  }
  if (target === "/admin/models") return pathname === "/admin/models" || pathname === "/models";
  if (target === "/token-usage") return pathname === "/token-usage" || pathname === "/usage";
  if (target === "/skill-packages") {
    return pathname === "/skill-packages" || pathname === "/skills";
  }
  if (target === "/knowledge-bases") {
    return pathname === "/knowledge-bases" || pathname === "/knowledge";
  }
  if (target === "/workbench") return pathname.startsWith("/workbench");
  if (target === "/remote-desktop") return pathname.startsWith("/remote-desktop");
  if (target === "/admin/backend") return pathname === "/admin/backend" || pathname === "/admin";
  if (target === "/admin/plugins") return pathname === "/admin/plugins";
  if (target === "/admin/security") return pathname === "/admin/security";
  if (target === "/admin/evolution") return pathname === "/admin/evolution";
  if (target === "/admin/advanced") return pathname === "/admin/advanced";
  return pathname === target || pathname.startsWith(`${target}/`);
}

export function titleKeyForPath(pathname: string): string {
  for (const group of NAV_GROUPS) {
    for (const item of group.items) {
      if (isNavActive(pathname, item.path)) return item.labelKey;
    }
  }
  if (pathname.startsWith("/solo")) return "solo.title";
  if (pathname.startsWith("/bao")) return "bao.title";
  if (pathname.startsWith("/setup")) return "setup.title";
  if (pathname.startsWith("/agent-config")) return "agentConfig.title";
  if (pathname.startsWith("/plugins/")) return "pluginPage.title";
  return "nav.home";
}
