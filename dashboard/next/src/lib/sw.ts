/**
 * Service worker lifecycle.
 *
 * Production registers `/sw.js` (emitted by the build) and never reloads on
 * `controllerchange` — that pattern caused refresh loops in WebKit. Updates
 * apply only when the user clicks the prompt, which calls `applyUpdate()`.
 *
 * Dev unregisters any leftover worker so it cannot fight HMR.
 */
let waiting: ServiceWorkerRegistration | null = null;
let applying = false;

export const UPDATE_READY_EVENT = "hc:pwa-update-ready";

export function hasPendingUpdate(): boolean {
  return waiting?.waiting != null;
}

export async function applyUpdate(): Promise<void> {
  if (applying) return;
  applying = true;
  const worker = waiting?.waiting;
  if (!worker) {
    window.location.reload();
    return;
  }
  await new Promise<void>((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      navigator.serviceWorker.removeEventListener("controllerchange", finish);
      resolve();
    };
    const timer = window.setTimeout(finish, 3000);
    navigator.serviceWorker.addEventListener("controllerchange", finish, { once: true });
    worker.postMessage({ type: "SKIP_WAITING" });
  });
  window.location.reload();
}

async function unregisterAll(): Promise<void> {
  const registrations = await navigator.serviceWorker.getRegistrations();
  await Promise.all(registrations.map((registration) => registration.unregister()));
  if ("caches" in window) {
    const keys = await caches.keys();
    await Promise.all(keys.map((key) => caches.delete(key)));
  }
}

export async function registerSW(): Promise<void> {
  if (!("serviceWorker" in navigator)) return;

  if (import.meta.env.DEV) {
    try {
      await unregisterAll();
    } catch {
      /* dev cleanup is best-effort */
    }
    return;
  }

  try {
    const registration = await navigator.serviceWorker.register("/sw.js", {
      scope: "/",
      updateViaCache: "none",
    });

    const announce = () => {
      waiting = registration;
      window.dispatchEvent(new CustomEvent(UPDATE_READY_EVENT));
    };

    if (registration.waiting) {
      if (navigator.serviceWorker.controller) announce();
      else registration.waiting.postMessage({ type: "SKIP_WAITING" });
    }

    registration.addEventListener("updatefound", () => {
      const installing = registration.installing;
      if (!installing) return;
      installing.addEventListener("statechange", () => {
        if (installing.state !== "installed") return;
        if (navigator.serviceWorker.controller) announce();
        else installing.postMessage({ type: "SKIP_WAITING" });
      });
    });

    window.setInterval(() => void registration.update(), 60 * 60 * 1000);
    const onVisible = () => {
      if (document.visibilityState === "visible") void registration.update();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("pageshow", onVisible);
  } catch (error) {
    console.warn("[sw] registration failed:", error);
  }
}
