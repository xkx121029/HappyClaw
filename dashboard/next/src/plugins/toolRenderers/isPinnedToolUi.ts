/** True when a plugin payload asks the host to render nothing at all. */
export function isSilentPluginUiData(data: unknown): boolean {
  if (!data || typeof data !== "object" || Array.isArray(data)) return false;
  const rec = data as Record<string, unknown>;
  if (rec.silent === true) return true;
  if (Array.isArray(rec.items) && rec.items.length === 0) return true;
  return false;
}
