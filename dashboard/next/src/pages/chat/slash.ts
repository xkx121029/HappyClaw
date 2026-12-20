import type { SlashCommand } from "@/api/composer";

/**
 * Filter the slash palette for the current draft.
 *
 * Returns `null` when the draft is not a slash query (so the menu stays shut),
 * otherwise the matching commands capped at `limit`.
 */
export function filterSlashCommands(
  commands: SlashCommand[],
  draft: string,
  limit = 8,
): SlashCommand[] | null {
  const match = /^\/([^\s]*)$/.exec(draft);
  if (!match) return null;
  const query = match[1].toLowerCase();
  if (!query) return commands.slice(0, limit);
  return commands
    .filter(
      (command) =>
        command.name.toLowerCase().startsWith(query) ||
        command.aliases.some((alias) => alias.toLowerCase().startsWith(query)),
    )
    .slice(0, limit);
}
