import { useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import {
  getSurfaceVersion,
  listPluginSurfaces,
  subscribeSurfaces,
} from "./registry";
import { SurfaceBoundary } from "./SurfaceBoundary";
import type { RegisteredSurface, SurfaceContext, SurfaceSlot } from "./types";

/**
 * Renders every plugin surface registered for one slot.
 *
 * Nothing is rendered when no plugin targets the slot, so the host layout is
 * unchanged for users who have not installed a visual plugin. ``context`` is
 * forwarded to each component; ``conversation.view`` uses it for the message
 * that is being decorated.
 *
 * Registrations that declare a ``group`` are rendered in stable groups with a
 * heading, so settings-style slots do not collapse into one flat list.
 */
export function PluginSurfaceSlot({
  slot,
  context,
}: {
  slot: SurfaceSlot;
  context?: SurfaceContext;
}) {
  useSyncExternalStore(subscribeSurfaces, getSurfaceVersion, getSurfaceVersion);
  const surfaces = listPluginSurfaces(slot);
  if (surfaces.length === 0) return null;

  const grouped = new Map<string, RegisteredSurface[]>();
  for (const surface of surfaces) {
    const key = surface.group?.trim() || "";
    const bucket = grouped.get(key);
    if (bucket) bucket.push(surface);
    else grouped.set(key, [surface]);
  }

  return (
    <>
      {[...grouped.entries()].map(([group, items]) => (
        <section
          key={group || "__default__"}
          data-plugin-surface-group={group || undefined}
          style={{ display: "contents" }}
        >
          {group ? (
            <div className="hc-plugin-surface-group-heading">
              {items[0]?.icon as ReactNode}
              <span>{group}</span>
            </div>
          ) : null}
          {items.map((surface) => {
            const Component = surface.component;
            return (
              <SurfaceBoundary
                key={`${surface.pluginId}:${surface.id}`}
                pluginId={surface.pluginId}
                surfaceId={surface.id}
              >
                <div
                  data-plugin-surface={`${surface.pluginId}:${surface.id}`}
                  data-plugin-surface-slot={slot}
                  data-plugin-surface-group={group || undefined}
                  style={{ display: "contents" }}
                >
                  <Component
                    host={surface.host}
                    pluginId={surface.pluginId}
                    surfaceId={surface.id}
                    title={surface.title}
                    context={context}
                  />
                </div>
              </SurfaceBoundary>
            );
          })}
        </section>
      ))}
    </>
  );
}
