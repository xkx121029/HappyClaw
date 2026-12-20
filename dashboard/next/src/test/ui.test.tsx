import { beforeAll, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const slashMock = vi.hoisted(() => ({
  list: vi.fn(async () => [
    {
      name: "help",
      command: "/help",
      aliases: ["h"],
      label_zh: "帮助",
      label_en: "Help",
      description_zh: "查看可用命令",
      description_en: "Show available commands",
    },
    {
      name: "new",
      command: "/new",
      aliases: [],
      label_zh: "新会话",
      label_en: "New chat",
      description_zh: "开始一段新对话",
      description_en: "Start a new conversation",
    },
  ]),
}));

vi.mock("@/api/composer", () => ({
  slashApi: { list: slashMock.list },
  textAssistApi: { run: vi.fn(async () => ({ text: "" })) },
}));

const { Tabs } = await import("@/ui/Data");
const { Drawer, Modal } = await import("@/ui/Overlay");
const { ToastViewport, toast } = await import("@/ui/Toast");
const { Composer } = await import("@/pages/chat/Composer");
const { default: i18n, initI18n } = await import("@/i18n");

beforeAll(async () => {
  await initI18n();
});

describe("Tabs", () => {
  const items = [
    { key: "a", label: "A" },
    { key: "b", label: "B" },
    { key: "c", label: "C" },
  ];

  it("exposes a tablist with one selected tab", () => {
    render(<Tabs items={items} value="a" onChange={() => {}} ariaLabel="demo tabs" />);
    const list = screen.getByRole("tablist", { name: "demo tabs" });
    const tabs = within(list).getAllByRole("tab");
    expect(tabs).toHaveLength(3);
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");
    expect(tabs[1]).toHaveAttribute("tabindex", "-1");
  });

  it("moves selection with arrow keys, Home and End", async () => {
    const user = userEvent.setup();
    let value = "a";
    const onChange = vi.fn((next: string) => {
      value = next;
    });
    const view = render(<Tabs items={items} value={value} onChange={onChange} ariaLabel="keys" />);
    const tab = screen.getByRole("tab", { name: "A" });
    tab.focus();

    await user.keyboard("{ArrowRight}");
    expect(onChange).toHaveBeenLastCalledWith("b");

    view.rerender(<Tabs items={items} value={value} onChange={onChange} ariaLabel="keys" />);
    screen.getByRole("tab", { name: "B" }).focus();
    await user.keyboard("{End}");
    expect(onChange).toHaveBeenLastCalledWith("c");

    view.rerender(<Tabs items={items} value={value} onChange={onChange} ariaLabel="keys" />);
    screen.getByRole("tab", { name: "C" }).focus();
    await user.keyboard("{Home}");
    expect(onChange).toHaveBeenLastCalledWith("a");
  });
});

describe("overlays", () => {
  it("closes the drawer on Escape and traps focus inside", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(
      <Drawer open onClose={onClose} title="Sessions" side="left">
        <button type="button">inner</button>
      </Drawer>,
    );

    const dialog = screen.getByRole("dialog", { name: "Sessions" });
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("renders no dialog while closed", () => {
    render(
      <Drawer open={false} onClose={() => {}} title="Hidden">
        <span>content</span>
      </Drawer>,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes the modal when the overlay is clicked", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(
      <Modal open onClose={onClose} title="Rename">
        <input aria-label="title" />
      </Modal>,
    );
    const dialog = screen.getByRole("dialog", { name: "Rename" });
    await user.click(dialog.parentElement as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});

describe("Composer", () => {
  it("filters slash commands and inserts the highlighted one", async () => {
    const user = userEvent.setup();
    render(
      <Composer agentId="main" streaming={false} onSend={() => {}} onStop={() => {}} />,
    );
    const input = screen.getByRole("textbox");
    await user.type(input, "/");
    const list = await screen.findByRole("listbox", { name: i18n.t("chat.slashCommands") });
    expect(within(list).getAllByRole("option")).toHaveLength(2);

    await user.keyboard("{ArrowDown}{Enter}");
    expect(input).toHaveValue("/new ");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("hides file tools in quick chat", async () => {
    render(
      <Composer agentId="main" streaming={false} quick onSend={() => {}} onStop={() => {}} />,
    );
    // Flush the slash-command request the composer fires on mount.
    await act(async () => {});
    expect(screen.queryByRole("button", { name: i18n.t("chat.attach") })).toBeNull();
    expect(screen.getByRole("textbox")).toHaveAttribute("placeholder", i18n.t("chat.quickPlaceholder"));
  });
});

describe("toasts", () => {
  it("announces errors politely through the live region", async () => {
    render(<ToastViewport />);
    act(() => {
      toast.error("boom");
    });
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("boom");
    const region = screen.getByRole("region", { name: i18n.t("shell.notifications") });
    expect(region).toHaveAttribute("aria-live", "polite");
  });
});