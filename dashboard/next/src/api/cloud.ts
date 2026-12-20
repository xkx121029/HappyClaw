import { request } from "./client";

const enc = encodeURIComponent;

export interface CloudStatus {
  authorized: boolean;
  state: "valid" | "expired" | "missing";
  expires_at?: number;
  remaining_seconds?: number;
  can_refresh?: boolean;
  error?: string;
  tccli_mirror?: "ok" | "skipped" | "failed";
}

export interface CloudRegion {
  id: string;
  name: string;
}

export interface CloudInstance {
  instance_id: string;
  name: string;
  region: string;
  zone: string;
  state: string;
  os_name: string;
  private_ips: string[];
  public_ips: string[];
  created_at: string;
  cpu: number;
  memory_gb: number;
}

export interface MetricPoint {
  t: number;
  v: number;
}

export interface CloudMetrics {
  instance_id: string;
  region: string;
  series: Record<string, MetricPoint[]>;
}

export const cloudApi = {
  status: () => request<CloudStatus>("/cloud/status"),
  authorize: () =>
    request<{ auth_url: string; state: string }>("/cloud/authorize", {
      method: "POST",
    }),
  callback: (body: { code: string; state: string }) =>
    request<CloudStatus>("/cloud/callback", { method: "POST", json: body }),
  refresh: () =>
    request<CloudStatus>("/cloud/refresh", { method: "POST" }),
  disconnect: () => request<void>("/cloud", { method: "DELETE" }),
  regions: async () => {
    const raw = await request<{ regions?: CloudRegion[] }>("/cloud/regions");
    return raw.regions ?? [];
  },
  instances: async (params: { region?: string; keyword?: string } = {}) => {
    const search = new URLSearchParams();
    if (params.region) search.set("region", params.region);
    if (params.keyword) search.set("keyword", params.keyword);
    const query = search.toString();
    const raw = await request<{ instances?: CloudInstance[] }>(
      `/cloud/instances${query ? `?${query}` : ""}`,
    );
    return raw.instances ?? [];
  },
  metrics: (region: string, instanceId: string) =>
    request<CloudMetrics>(
      `/cloud/metrics?region=${enc(region)}&instance_id=${enc(instanceId)}`,
    ),
  metricsBatch: (body: { region: string; instance_ids: string[] }) =>
    request<{ metrics?: CloudMetrics[] }>("/cloud/metrics/batch", {
      method: "POST",
      json: body,
    }),
  clusterTrend: (body: { region: string; instance_ids: string[] }) =>
    request<{ series?: Record<string, MetricPoint[]> }>(
      "/cloud/metrics/cluster-trend",
      { method: "POST", json: body },
    ),
  action: (body: {
    region: string;
    instance_id: string;
    action: "start" | "stop" | "reboot";
  }) => request<{ ok: boolean }>("/cloud/action", { method: "POST", json: body }),
  importFromTccli: () =>
    request<CloudStatus>("/cloud/import-from-tccli", { method: "POST" }),
};
