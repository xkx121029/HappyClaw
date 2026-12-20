import { useEffect, useState } from "react";
import { systemApi } from "@/api/system";

let cached: string | undefined;
let inflight: Promise<string> | null = null;

function load(): Promise<string> {
  if (cached) return Promise.resolve(cached);
  if (inflight) return inflight;
  const promise = systemApi
    .timezone()
    .then((result) => {
      cached = result.timezone;
      return result.timezone;
    })
    .catch(() => {
      const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
      cached = zone;
      return zone;
    })
    .finally(() => {
      inflight = null;
    });
  inflight = promise;
  return promise;
}

/** Server timezone from `config.json`; falls back to the browser's zone. */
export function useServerTimezone(): string | undefined {
  const [timeZone, setTimeZone] = useState<string | undefined>(cached);
  useEffect(() => {
    if (cached) {
      setTimeZone(cached);
      return;
    }
    let alive = true;
    void load().then((zone) => {
      if (alive) setTimeZone(zone);
    });
    return () => {
      alive = false;
    };
  }, []);
  return timeZone;
}
