import { createElement, type ComponentType } from "react";

import { registerPluginSurface } from "../surfaces/registry";
import type { SurfaceProps, SurfaceSlot } from "../surfaces/types";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import { mapDshSlot } from "./mapSlot";

/** Shape a DSH client bundle passes to ``slots.register(spec, component)``. */
export interface DshSlotSpec {
  name: string;
  id?: string;
  order?: number;
  label?: string;
  title?: string;
  [key: string]: unknown;
}

export type DshSlotComponent = ComponentType<Record<string, unknown>>;

export interface DshSlotEntry {
  slot: string;
  mappedSlot: SurfaceSlot;
  id: string;
  order: number;
  title: string;
  dispose: () => void;
}

type Disposer = () => void;

function collectDisposer(result: unknown): Disposer {
  if (typeof result === "function") return result as Disposer;
  // DSH allows generator callbacks that ``yield`` registrations.
  if (result && typeof (result as Iterable<unknown>)[Symbol.iterator] === "function") {
    const disposers: Disposer[] = [];
    try {
      for (const item of result as Iterable<unknown>) {
        if (typeof item === "function") disposers.push(item as Disposer);
      }
    } catch {
      /* a broken generator must not leak earlier registrations */
    }
    return () => {
      for (const dispose of disposers.splice(0).reverse()) {
        try {
          dispose();
        } catch {
          /* teardown is best effort */
        }
      }
    };
  }
  return () => {};
}

/**
 * DSH ``ctx.slots`` service, bridged onto HappyClaw's surface registry.
 *
 * A DSH client plugin calls ``slots.inject(name, cb)`` and inside registers
 * components with ``slots.register(spec, component)``. Both are honoured
 * immediately for slots the Dashboard renders; unsupported slots are recorded
 * in ``unsupported`` and reported instead of silently disappearing.
 */
export class DshSlotsService {
  readonly entries: DshSlotEntry[] = [];
  readonly unsupported: string[] = [];
  private readonly disposers = new Set<Disposer>();

  constructor(
    private readonly pluginId: string,
    private readonly host: HappyClawPluginUIHost,
  ) {}

  /** Slots the Dashboard renders right now, mapped from DSH slot names. */
  supports(slot: string): boolean {
    return mapDshSlot(slot) !== null;
  }

  inject(slotName: string, callback: () => unknown): Disposer {
    const mapped = mapDshSlot(slotName);
    if (!mapped) {
      this.unsupported.push(String(slotName));
      return () => {};
    }
    let dispose: Disposer = () => {};
    try {
      dispose = collectDisposer(callback());
    } catch (err) {
      this.unsupported.push(`${slotName}:${err instanceof Error ? err.message : String(err)}`);
      return () => {};
    }
    this.disposers.add(dispose);
    return () => {
      this.disposers.delete(dispose);
      dispose();
    };
  }

  register(spec: DshSlotSpec, component: DshSlotComponent): Disposer {
    if (!spec || typeof spec.name !== "string" || typeof component !== "function") {
      throw new Error("DSH_SLOT_REGISTER_FAILED");
    }
    const mapped = mapDshSlot(spec.name);
    if (!mapped) {
      this.unsupported.push(spec.name);
      return () => {};
    }
    const localId = String(spec.id ?? spec.name).replace(/[^A-Za-z0-9._:-]/g, "_");
    const id = `dsh:${localId}`;
    const title = String(spec.label ?? spec.title ?? spec.name);
    const order = Number.isFinite(Number(spec.order)) ? Number(spec.order) : 100;
    const Component = component;
    const Wrapped = (props: SurfaceProps) =>
      createElement(Component as ComponentType<Record<string, unknown>>, {
        ...props,
        host: props.host,
        pluginId: props.pluginId,
        surfaceId: props.surfaceId,
        title: props.title,
        context: props.context,
      });
    const disposeSurface = registerPluginSurface(
      this.pluginId,
      { id, slot: mapped, title, order, component: Wrapped },
      this.host,
    );
    const entry: DshSlotEntry = {
      slot: spec.name,
      mappedSlot: mapped,
      id,
      order,
      title,
      dispose: disposeSurface,
    };
    this.entries.push(entry);
    const dispose = () => {
      disposeSurface();
      const index = this.entries.indexOf(entry);
      if (index >= 0) this.entries.splice(index, 1);
    };
    this.disposers.add(dispose);
    return dispose;
  }

  list(): DshSlotEntry[] {
    return [...this.entries];
  }

  /** DSH Component Factories are not part of the HappyClaw surface contract. */
  registerFactory(): Disposer {
    this.unsupported.push("slots.registerFactory");
    return () => {};
  }

  /** Tear down every registration this plugin made through the bridge. */
  dispose(): void {
    for (const dispose of [...this.disposers]) {
      try {
        dispose();
      } catch {
        /* teardown is best effort */
      }
    }
    this.disposers.clear();
    this.entries.length = 0;
  }
}
