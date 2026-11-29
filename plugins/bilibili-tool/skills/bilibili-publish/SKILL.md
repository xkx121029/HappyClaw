---
name: bilibili-publish
description: >-
  Guide a two-step Bilibili upload with the bilibili-tool plugin: validate and
  stage a draft first, then publish only after explicit user confirmation.
  Trigger when the user asks to upload, publish, or schedule a video to Bilibili,
  or to rehearse an upload safely.
metadata:
  happyclaw:
    emoji: "📺"
---

# Bilibili upload

The plugin exposes two write tools. Never skip step 1.

## 1. Stage (no side effects)

Collect from the user:

- `file_path`: absolute path to the video (mp4 / flv / mov / mkv, ≤ 8 GB)
- `title`: ≤ 80 characters
- `desc`, `tid` (category id, default 21 = 日常), `tags`, `copyright` (1 原创 / 2 转载)
- `dtime`: Unix seconds for scheduled publishing, `0` for immediate

Call `bili_upload_stage` with `file_path`, optional `cover_path` and the metadata.
It validates the file, hashes it, and returns a `stage_id`, `preview` and
`warnings`. Show the preview and every warning to the user.

## 2. Confirm

Only after the user explicitly agrees, call `bili_upload_commit` with
`stage_id` and `confirm=true`. The same `stage_id` is idempotent: repeating the
call returns the first result instead of publishing twice.

If `BILI_DRY_RUN=1` is set, commit returns `dry_run=true` and does not contact
Bilibili — say so clearly.

## Handling failures

- `BILI_NOT_FOUND`: the Rust binary is missing; reinstall the plugin or set
  `HAPPYCLAW_BILI_DATA_DIR` / `HAPPYCLAW_BILI_BIN`.
- Login / CSRF errors: send the user to the plugin's 账号 page to scan the QR
  code, then retry.
- Staging older than 24 hours: stage again.

## Safety

- Never call commit without a fresh user confirmation in the same turn.
- Never invent a `stage_id`.
- Do not loop retries on upload failures; report the code and stop.
