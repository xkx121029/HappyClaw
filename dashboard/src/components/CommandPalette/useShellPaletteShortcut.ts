import { useEffect } from "react";

/**
 * Ctrl/Cmd+K anywhere in the shell.
 *
 * Kept in its own module so lazy-loading `ShellCommandPalette` does not drag the
 * palette (and its lucide/nav imports) back into the first-screen chunk.
 *
 * The chat page binds the same key for its richer palette and calls
 * `preventDefault`, so this handler yields whenever a page already took it.
 */
export function useShellPaletteShortcut(
  enabled: boolean,
  onOpen: () => void,
): void {
  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const mod = event.metaKey || event.ctrlKey;
      if (!mod || event.defaultPrevented) return;
      if (event.key.toLowerCase() !== "k" || event.shiftKey || event.altKey) {
        return;
      }
      event.preventDefault();
      onOpen();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [enabled, onOpen]);
}
