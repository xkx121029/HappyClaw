---
name: bilibili-autoloop
description: >-
  Drive the bilibili-tool self-loop: watch recommended videos, like / favorite /
  coin / comment, post dynamics, reply to and send private messages, and publish
  staged uploads within daily limits. Trigger when the user asks to run the
  Bilibili auto loop, schedule recurring Bilibili activity, or inspect / tune
  the loop policy.
metadata:
  happyclaw:
    emoji: "🔁"
---

# Bilibili auto loop

All loop logic lives in the Rust engine (`bili loop ...`). The plugin tools are
thin adapters. Writes are real unless `dry_run=true`.

## Inspect first

Call `bili_loop_status`. It returns the stored config, effective daily limits,
today's counters and remaining quota, the current video, recent actions, the
log tail and `stopped_reason`. If `stopped_reason` is set (risk control or
login loss), tell the user and do not retry blindly; ask them to re-login on the
账号 page or wait.

## Tune the policy (optional)

Call `bili_loop_config` with a JSON patch string. Supported keys:

- `actions`: subset/order of `["watch","like","fav","coin","comment"]`
- `feed_source`: `rcmd` | `popular` | `search` (search needs `keywords`)
- `keywords`, `watch_seconds`, `min_interval_seconds`, `coin_count`
- `daily_limits`: per-action caps (clamped by Rust: like ≤ 100, comment ≤ 20,
  dynamic ≤ 10, dm ≤ 50, dm_reply ≤ 50, upload ≤ 5, watch ≤ 100)
- `comment_templates` (placeholders `{title}` `{author}` `{bvid}`)
- `dynamic_templates` (placeholder `{date}`)
- `dm_auto_reply`: `{enabled, default_reply, rules:[{keyword, reply}]}`
- `dm_targets`: `[{mid, text}]` (placeholder `{date}`)
- `pending_stages`: stage ids from `bili_upload_stage` to publish inside the loop

Prefer editing through the plugin's 自循环 page unless the user asks for CLI.
Do not raise caps without the user's explicit agreement.

## Run

- One step: `bili_loop_step(confirm=true)` or `bili_loop_step(dry_run=true)` to rehearse.
- Bounded run: `bili_loop_run(cycles=1, interval_seconds=0, confirm=true)`.
- Long run: `bili_loop_run(cycles=0, interval_seconds=15, confirm=true)` — runs until
  timeout (about 9 minutes), idle, or risk stop.
- Recurring: create a schedule that calls `bili_loop_run(cycles=1,
  interval_seconds=0, confirm=true)` every 30 minutes.

`dry_run=true` never writes to Bilibili and never mutates loop state.

## Reset

`bili_loop_reset(what="counters")` clears today's counters and `stopped_reason`;
`what="seen"` clears watched history / dedupe keys; `what="all"` clears state.

## Safety

- Only call `bili_loop_run` with `confirm=true` after the user explicitly asked
  to run the loop in the current conversation.
- Never invent DM targets, comment text, or stage ids; use what the user
  configured or supplied.
- Report `stopped_reason`, counters and outcomes back to the user.
- Remind the user that automated activity must follow Bilibili's community
  rules and rate limits.
