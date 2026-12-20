import { request } from "./client";

export interface SlashCommand {
  name: string;
  command: string;
  aliases: string[];
  label_en?: string;
  label_zh?: string;
  description_en?: string;
  description_zh?: string;
  usage?: string;
  icon?: string;
  tone?: string;
  category?: string;
  client_action?: "none" | "new_chat" | "cancel_stream" | "switch_agent";
}

export const slashApi = {
  list: async (origin = "ui") => {
    const raw = await request<{ origin?: string; commands?: SlashCommand[] }>(
      `/slash/commands?origin=${encodeURIComponent(origin)}`,
    );
    return raw.commands ?? [];
  },
};

export type AssistKind = "chat.prompt" | "chat.thread_title" | "form.field";

export const textAssistApi = {
  run: (body: {
    kind: AssistKind;
    text?: string;
    context?: Record<string, unknown>;
    agent_id?: string;
  }) =>
    request<{ text: string }>("/text/assist", {
      method: "POST",
      json: { locale: "zh", ...body },
    }),
};
