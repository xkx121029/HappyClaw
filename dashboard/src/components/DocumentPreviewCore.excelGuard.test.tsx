import { render, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const { readMock } = vi.hoisted(() => ({ readMock: vi.fn() }));

// The size guard must short-circuit before xlsx.read(); mocking the module
// proves the parse entry is never reached for oversized buffers.
vi.mock("xlsx", () => ({
  default: { read: readMock, utils: {} },
}));

import DocumentPreviewCore from "./DocumentPreviewCore";

describe("DocumentPreviewCore excel size guard", () => {
  it("refuses buffers over EXCEL_MAX_BYTES and explains why", async () => {
    // jsdom 的 Blob 没有 arrayBuffer()，直接用真实 Blob 会让用例在更早的
    // 「读取字节」一步就抛错，从而"恰好"匹配到通用失败文案——这里显式给出
    // 一个能返回 21 MB 字节的 Blob 替身，确保走到体积守卫本身。
    const oversized = {
      type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      size: 21 * 1024 * 1024,
      arrayBuffer: async () => new ArrayBuffer(21 * 1024 * 1024),
    } as unknown as Blob;
    const { container, queryByText } = render(
      <DocumentPreviewCore
        kind="excel"
        filename="huge.xlsx"
        fetchBlob={() => Promise.resolve(oversized)}
      />,
    );

    await waitFor(() => {
      // 文案要说明「文件过大」，而不是通用失败——后者会让用户以为重试有用。
      expect(container.textContent).toContain("20 MB");
    });
    expect(container.textContent).not.toContain("无法加载预览");
    // 重试必然再次失败，因此不提供重试按钮。
    expect(queryByText("Retry")).toBeNull();
    expect(readMock).not.toHaveBeenCalled();
  });
});
