import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import i18n from "@/i18n";
import { cx } from "@/lib/cx";
import {
  useClickOutside,
  useEscape,
  useFocusTrap,
  useScrollLock,
} from "@/lib/dom";
import { Button, IconButton } from "./Button";

function Portal({ children }: { children: ReactNode }) {
  // Resolve the host on the first render: an effect would mount the panel one
  // paint late, and the focus trap (which reads its container ref on mount)
  // would run while the panel is still absent.
  const [host] = useState<HTMLElement | null>(() =>
    typeof document === "undefined" ? null : document.body,
  );
  return host ? createPortal(children, host) : null;
}

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  description?: ReactNode;
  size?: "sm" | "md" | "lg" | "xl";
  footer?: ReactNode;
  children: ReactNode;
  closeOnOverlay?: boolean;
  labelledBy?: string;
}

export function Modal({
  open,
  onClose,
  title,
  description,
  size = "md",
  footer,
  children,
  closeOnOverlay = true,
  labelledBy,
}: ModalProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const titleId = useRef(`hc-modal-${Math.random().toString(36).slice(2, 9)}`).current;
  useFocusTrap(panelRef, open);
  useScrollLock(open);
  useEscape(open, onClose);

  if (!open) return null;
  return (
    <Portal>
      <div
        className="hc-overlay"
        onPointerDown={(event) => {
          if (closeOnOverlay && event.target === event.currentTarget) onClose();
        }}
      >
        <div
          ref={panelRef}
          className={cx("hc-modal", size !== "md" && `hc-modal--${size}`)}
          role="dialog"
          aria-modal="true"
          aria-labelledby={labelledBy ?? (title ? titleId : undefined)}
          tabIndex={-1}
        >
          {title || description ? (
            <div className="hc-modal__head">
              <div>
                {title ? (
                  <div className="hc-modal__title" id={titleId}>
                    {title}
                  </div>
                ) : null}
                {description ? <div className="hc-modal__desc">{description}</div> : null}
              </div>
              <IconButton
                label={i18n.t("common.close")}
                size="sm"
                icon={<X size={16} />}
                onClick={onClose}
              />
            </div>
          ) : null}
          <div className="hc-modal__body">{children}</div>
          {footer ? <div className="hc-modal__foot">{footer}</div> : null}
        </div>
      </div>
    </Portal>
  );
}

export interface DrawerProps {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  side?: "left" | "right";
  wide?: boolean;
  footer?: ReactNode;
  children: ReactNode;
}

export function Drawer({
  open,
  onClose,
  title,
  side = "right",
  wide,
  footer,
  children,
}: DrawerProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  useFocusTrap(panelRef, open);
  useScrollLock(open);
  useEscape(open, onClose);

  if (!open) return null;
  return (
    <Portal>
      <div className="hc-drawer-overlay" onPointerDown={onClose} />
      <aside
        ref={panelRef}
        className={cx(
          "hc-drawer",
          side === "left" && "hc-drawer--left",
          wide && "hc-drawer--wide",
        )}
        role="dialog"
        aria-modal="true"
        aria-label={typeof title === "string" ? title : undefined}
        tabIndex={-1}
      >
        <div className="hc-drawer__head">
          <div className="hc-modal__title">{title}</div>
          <IconButton
            label={i18n.t("common.close")}
            size="sm"
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>
        <div className="hc-drawer__body">{children}</div>
        {footer ? <div className="hc-drawer__foot">{footer}</div> : null}
      </aside>
    </Portal>
  );
}

type Placement = "bottom-start" | "bottom-end" | "top-start" | "top-end" | "right-start";

export interface PopoverProps {
  open: boolean;
  onClose: () => void;
  anchorRef: RefObject<HTMLElement | null>;
  placement?: Placement;
  width?: number;
  children: ReactNode;
  className?: string;
}

export function Popover({
  open,
  onClose,
  anchorRef,
  placement = "bottom-start",
  width,
  children,
  className,
}: PopoverProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const [style, setStyle] = useState<{ top: number; left: number }>({ top: -9999, left: -9999 });
  const refs = useRef([panelRef, anchorRef]).current;

  useClickOutside(refs, open, onClose);
  useEscape(open, onClose);

  const place = useCallback(() => {
    const anchor = anchorRef.current;
    const panel = panelRef.current;
    if (!anchor || !panel) return;
    const rect = anchor.getBoundingClientRect();
    const panelRect = panel.getBoundingClientRect();
    const gap = 6;
    let top = rect.bottom + gap;
    let left = placement.endsWith("end") ? rect.right - panelRect.width : rect.left;
    if (placement.startsWith("top")) top = rect.top - panelRect.height - gap;
    if (placement === "right-start") {
      top = rect.top;
      left = rect.right + gap;
    }
    const maxLeft = window.innerWidth - panelRect.width - 8;
    const maxTop = window.innerHeight - panelRect.height - 8;
    left = Math.max(8, Math.min(left, maxLeft));
    if (top > maxTop) top = Math.max(8, rect.top - panelRect.height - gap);
    setStyle({ top, left });
  }, [anchorRef, placement]);

  useLayoutEffect(() => {
    if (!open) return;
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, place]);

  if (!open) return null;
  return (
    <Portal>
      <div
        ref={panelRef}
        className={cx("hc-popover", className)}
        style={{ top: style.top, left: style.left, width }}
        role="menu"
      >
        {children}
      </div>
    </Portal>
  );
}

export interface TooltipProps {
  label: string;
  children: ReactNode;
  side?: "top" | "bottom";
}

export function Tooltip({ label, children, side = "top" }: TooltipProps) {
  const wrapRef = useRef<HTMLSpanElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const timer = useRef<number | undefined>(undefined);

  const show = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      const rect = wrapRef.current?.getBoundingClientRect();
      if (!rect) return;
      setPos({
        top: side === "top" ? rect.top - 8 : rect.bottom + 8,
        left: rect.left + rect.width / 2,
      });
    }, 320);
  };
  const hide = () => {
    window.clearTimeout(timer.current);
    setPos(null);
  };

  useEffect(() => () => window.clearTimeout(timer.current), []);

  return (
    <span
      ref={wrapRef}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={show}
      onBlur={hide}
      style={{ display: "inline-flex" }}
    >
      {children}
      {pos ? (
        <Portal>
          <div
            className="hc-tooltip"
            role="tooltip"
            style={{
              top: pos.top,
              left: pos.left,
              transform: side === "top" ? "translate(-50%, -100%)" : "translate(-50%, 0)",
            }}
          >
            {label}
          </div>
        </Portal>
      ) : null}
    </span>
  );
}

export interface ConfirmDialogProps {
  open: boolean;
  title: ReactNode;
  description?: ReactNode;
  confirmText?: string;
  cancelText?: string;
  danger?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmText = i18n.t("common.confirm"),
  cancelText = i18n.t("common.cancel"),
  danger,
  busy,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  return (
    <Modal
      open={open}
      onClose={onCancel}
      title={title}
      size="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onCancel} disabled={busy}>
            {cancelText}
          </Button>
          <Button
            variant={danger ? "danger" : "primary"}
            onClick={onConfirm}
            loading={busy}
          >
            {confirmText}
          </Button>
        </>
      }
    >
      {description ? <p style={{ color: "var(--hc-text-2)" }}>{description}</p> : null}
    </Modal>
  );
}
