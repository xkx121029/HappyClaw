import { useCallback } from "react";
import { useLocation, useNavigate } from "react-router-dom";

/**
 * Tabs that live in the URL (`/workbench/terminal`) instead of component state.
 * Deep links, back/forward and refresh all land on the same tab.
 */
export function usePathTabs<T extends string>({
  basePath,
  tabs,
  defaultTab,
  storageKey,
}: {
  basePath: string;
  tabs: readonly T[];
  defaultTab: T;
  storageKey?: string;
}) {
  const location = useLocation();
  const navigate = useNavigate();
  const rest = location.pathname.slice(basePath.length).replace(/^\/+/, "");
  const segment = rest.split("/")[0] ?? "";
  const activeTab = (tabs as readonly string[]).includes(segment)
    ? (segment as T)
    : defaultTab;

  const handleTabChange = useCallback(
    (tab: T) => {
      if (storageKey) {
        try {
          localStorage.setItem(storageKey, tab);
        } catch {
          /* storage blocked — the URL still carries the tab */
        }
      }
      navigate(`${basePath}/${tab}`, { replace: true });
    },
    [basePath, navigate, storageKey],
  );

  return { activeTab, handleTabChange };
}

/** Last tab the user picked, falling back to the page default. */
export function lastTab<T extends string>(
  storageKey: string,
  tabs: readonly T[],
  fallback: T,
): T {
  try {
    const raw = localStorage.getItem(storageKey);
    if (raw && (tabs as readonly string[]).includes(raw)) return raw as T;
  } catch {
    /* storage blocked */
  }
  return fallback;
}
