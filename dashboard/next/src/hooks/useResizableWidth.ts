import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";

interface ResizableWidthOptions {
  /** localStorage key used to persist the user's choice. */
  key: string;
  initial: number;
  min: number;
  max: number;
}

/**
 * Pointer + keyboard resizing for a single column. Each drag updates the width
 * live and persists it; the handle is an ARIA separator so keyboard users can
 * resize with the arrow keys.
 */
export function useResizableWidth({ key, initial, min, max }: ResizableWidthOptions) {
  const [width, setWidthState] = useState(() => {
    try {
      const stored = window.localStorage.getItem(key);
      const value = stored === null ? Number.NaN : Number(stored);
      return Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : initial;
    } catch {
      return initial;
    }
  });
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ x: number; width: number; direction: 1 | -1 } | null>(null);

  const clamp = useCallback(
    (value: number) => Math.min(max, Math.max(min, Math.round(value))),
    [max, min],
  );

  const commit = useCallback(
    (value: number) => {
      setWidthState(value);
      try {
        window.localStorage.setItem(key, String(value));
      } catch {
        // Private mode: the in-memory width still applies this session.
      }
    },
    [key],
  );

  const beginDrag = useCallback(
    (event: ReactPointerEvent<HTMLElement>, direction: 1 | -1 = 1) => {
      if (event.button !== 0) return;
      event.preventDefault();
      dragRef.current = { x: event.clientX, width, direction };
      setDragging(true);
    },
    [width],
  );

  useEffect(() => {
    if (!dragging) return;
    const onMove = (event: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      commit(clamp(drag.width + (event.clientX - drag.x) * drag.direction));
    };
    const onUp = () => {
      dragRef.current = null;
      setDragging(false);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [clamp, commit, dragging]);

  const handleProps = useCallback(
    (direction: 1 | -1 = 1) => ({
      role: "separator" as const,
      tabIndex: 0,
      "aria-orientation": "vertical" as const,
      "aria-valuemin": min,
      "aria-valuemax": max,
      "aria-valuenow": width,
      "data-dragging": dragging,
      onPointerDown: (event: ReactPointerEvent<HTMLElement>) => beginDrag(event, direction),
      onKeyDown: (event: ReactKeyboardEvent<HTMLElement>) => {
        if (event.key === "ArrowLeft") {
          event.preventDefault();
          commit(clamp(width - 16 * direction));
        } else if (event.key === "ArrowRight") {
          event.preventDefault();
          commit(clamp(width + 16 * direction));
        } else if (event.key === "Home") {
          event.preventDefault();
          commit(clamp(initial));
        }
      },
    }),
    [beginDrag, clamp, commit, dragging, initial, max, min, width],
  );

  return { width, setWidth: commit, dragging, beginDrag, handleProps };
}
