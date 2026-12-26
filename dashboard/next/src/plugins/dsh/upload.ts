import { requestUpload } from "@/api/client";
import type { ChatAttachment } from "@/api/types";

/** Upload a plugin attachment to the current agent (legacy DSH shim API). */
export async function uploadFile(
  agentId: string,
  file: File,
): Promise<ChatAttachment> {
  const form = new FormData();
  form.append("file", file);
  return requestUpload<ChatAttachment>(
    `/agents/${encodeURIComponent(agentId)}/upload`,
    form,
  );
}
