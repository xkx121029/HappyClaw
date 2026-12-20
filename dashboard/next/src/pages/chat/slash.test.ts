import { describe, expect, it } from "vitest";
import type { SlashCommand } from "@/api/composer";
import { filterSlashCommands } from "./slash";

const commands: SlashCommand[] = [
  { name: "help", command: "/help", aliases: ["h", "?"] },
  { name: "history", command: "/history", aliases: [] },
  { name: "model", command: "/model <name>", aliases: ["m"] },
  { name: "new", command: "/new", aliases: ["n"] },
];

describe("filterSlashCommands", () => {
  it("stays closed for normal text", () => {
    expect(filterSlashCommands(commands, "hello")).toBeNull();
    expect(filterSlashCommands(commands, "/help me")).toBeNull();
    expect(filterSlashCommands(commands, "")).toBeNull();
  });

  it("lists everything for a bare slash", () => {
    expect(filterSlashCommands(commands, "/")).toHaveLength(4);
  });

  it("matches by name prefix", () => {
    expect(filterSlashCommands(commands, "/he")?.map((c) => c.name)).toEqual(["help"]);
    expect(filterSlashCommands(commands, "/hi")?.map((c) => c.name)).toEqual(["history"]);
  });

  it("matches by alias", () => {
    expect(filterSlashCommands(commands, "/m")?.map((c) => c.name)).toEqual(["model"]);
    expect(filterSlashCommands(commands, "/n")?.map((c) => c.name)).toEqual(["new"]);
  });

  it("is case-insensitive and caps the list", () => {
    expect(filterSlashCommands(commands, "/HE")?.map((c) => c.name)).toEqual(["help"]);
    expect(filterSlashCommands(commands, "/", 2)).toHaveLength(2);
  });

  it("returns an empty list when nothing matches", () => {
    expect(filterSlashCommands(commands, "/zzz")).toEqual([]);
  });
});
