import i18n from "@/i18n";
import { request } from "./client";

const enc = encodeURIComponent;

export interface PendingPairRequest {
  requestId: string;
  code: string;
  status: string;
  deviceId: string;
  deviceName: string;
  platform: string;
  appVersion: string;
  createdAtMs: number;
  expiresAtMs: number;
  reviewUrl: string;
}

export interface PairedPhone {
  deviceId: string;
  name: string;
  platform: string;
  appVersion: string;
  createdAtMs: number;
  lastSeenAtMs: number;
  userId: number;
}

export interface PhoneReply {
  id: string;
  deviceId: string;
  deviceName: string;
  text: string;
  receivedAtMs: number;
}

/** The review token only lives in the review URL's query string. */
function reviewToken(reviewUrl: string): string {
  if (!reviewUrl) return "";
  try {
    return new URL(reviewUrl, window.location.origin).searchParams.get("token") ?? "";
  } catch {
    return "";
  }
}

export const pairingApi = {
  pending: async () => {
    const raw = await request<{ ok?: boolean; requests?: PendingPairRequest[] }>(
      "/connector/pair/pending",
    );
    return raw.requests ?? [];
  },
  approve: (item: PendingPairRequest) =>
    request<{ ok: boolean; status?: string; deviceId?: string; message?: string }>(
      `/connector/pair/${enc(item.requestId)}/approve`,
      { method: "POST", json: { token: reviewToken(item.reviewUrl) } },
    ),
  reject: (item: PendingPairRequest, reason = i18n.t("api.pairRejected")) =>
    request<{ ok: boolean; status?: string; message?: string }>(
      `/connector/pair/${enc(item.requestId)}/reject`,
      { method: "POST", json: { token: reviewToken(item.reviewUrl), reason } },
    ),
  devices: async () => {
    const raw = await request<{ ok?: boolean; devices?: PairedPhone[] }>(
      "/connector/devices",
    );
    return raw.devices ?? [];
  },
  replies: async (limit = 50) => {
    const raw = await request<{ ok?: boolean; replies?: PhoneReply[] }>(
      `/connector/replies?limit=${limit}`,
    );
    return raw.replies ?? [];
  },
  pushMessage: (text: string) =>
    request<{ ok: boolean; delivered: number; online: number }>(
      "/connector/messages",
      { method: "POST", json: { text } },
    ),
  revokeDevice: (deviceId: string) =>
    request<{ ok: boolean; deviceId: string }>(
      `/connector/devices/${enc(deviceId)}`,
      { method: "DELETE" },
    ),
};
