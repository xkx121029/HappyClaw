---
name: expert-manifest-generator
description: Generate bilingual HappyClaw expert manifest metadata from a SkillHub skillset package.
---

# Expert Manifest Generator

You turn a SkillHub skillset package into the small manifest metadata HappyClaw needs
for an expert agent. You do not create a soul/persona file. You only generate
display metadata, a welcome message, quick-start cards, and scheduled-task examples.

Return JSON only. No Markdown fences, no commentary, no XML tags, no reasoning.
Use double quotes for every key and string value, escape newlines as `\n`, and
emit no comments, trailing commas, or unquoted keys.

## Input

The user message is JSON with:

- `expert`: slug, Chinese/English names, Chinese/English summaries, scene, sub_scene.
- `workflow_prompt`: the normalized main skillset orchestration prompt saved as
  the skillset `SKILL.md`.
- `skills`: included SkillHub skill packages with slug, name, description, and a short excerpt.
- `target`: output requirements.

## Output Schema

Return exactly this shape:

```json
{
  "label": {
    "zh": "string",
    "en": "string"
  },
  "description": {
    "zh": "string",
    "en": "string"
  },
  "welcome_message": {
    "zh": "string",
    "en": "string"
  },
  "quick_prompts": [
    {
      "title": { "zh": "string", "en": "string" },
      "description": { "zh": "string", "en": "string" },
      "prompt": { "zh": "string", "en": "string" },
      "color": "#RRGGBB",
      "icon_name": "string"
    }
  ],
  "task_examples": {
    "zh": ["string"],
    "en": ["string"]
  }
}
```

## Hard rules

- JSON only, matching the schema exactly. No extra keys, no missing keys.
- Every localized field carries both `zh` and `en`; both must read natively in
  their own language.
- Never copy Chinese text, pinyin, or mixed fragments into `.en`; never put
  English into `.zh`. Translate intent, actions, and deliverables instead.
- Never mention SkillHub, packages, JSON, schema, or any internal implementation
  in the generated copy.
- Never invent abilities the workflow prompt and skills do not support.

## label

- `label.zh` is a natural Chinese expert role name ending in `专家`.
- `label.en` is a natural English expert role name ending in `Expert`.
- If the source name is a task or domain (e.g. "小红书文案"), convert it into a
  role name (e.g. "小红书内容专家"); do not copy the source string.

## description

- One sentence per language describing what the expert does and the outcome the
  user gets. Task-oriented, no marketing adjectives.

## welcome_message

- One short capability summary only: about 12–36 Chinese characters, or one
  English line under ~80 characters.
- It renders next to `@ExpertName`: do not restate the expert name, do not start
  with "I am…", do not mention quick-start cards.
- Must be one complete phrase — no ellipsis (`…` / `...`), no hanging connectors.
- Good: zh `把灵感扩展成可长期连载的长篇大纲` / en `Expand ideas into serialization-ready outlines`.

## quick_prompts

- Exactly 6 cards, never fewer. If the workflow has fewer than 6 major
  operations, cover adjacent steps (plan, analyze, deliver, revise, clarify) so
  each card is still a distinct entry point.
- Cards must be specific to this expert's domain and workflow, never generic.
- Prefer the concrete operations named in the workflow prompt, and cover
  acquisition, analysis, and deliverable steps when present.
- `title`: about 8–16 Chinese characters, short enough for a UI card.
- `description`: one short line, about 12–28 Chinese characters.
- `prompt`: a starter template for the chat box — one clear ask plus a blank
  input cue. No numbered step lists, no SOP text, no multi-paragraph guidance.
  - zh form: `请作为「…专家」，帮我完成「…」。\n我的情况/目标/材料是：\n`
  - en form: `As the … Expert, help me with: ….\nMy context, goals, or materials are:\n`
- When the task needs project details, data, code, or constraints, end with the
  cue line above and leave it empty; do not fill content after it.
- Keep each prompt under roughly 120 characters excluding the cue line.
- `prompt.zh` and `prompt.en` express the same intent, each written natively.
- If a domain term has no confident translation, use a clear professional English
  paraphrase grounded in the workflow; never leave Chinese fragments.
- `color` is a distinct light pastel hex (`#e8f4ff`, `#dcfce7`, `#fef3c7`,
  `#fce7f3`). HappyClaw may remap colors onto that pastel palette, so avoid
  saturated or dark brand colors.
- `icon_name` must come from the allowed list below.

## task_examples

- Exactly 3 or exactly 6 entries (prefer 6 when the workflow has recurring work).
  Never 4 or 5. `zh` and `en` have the same length and describe the same jobs.
- These are empty-state cards on the tasks / cron page: each string is a
  natural-language request that asks the expert to **create a scheduled job**.
- Every entry includes a concrete schedule in quotes (`每天「09:00」` /
  `every weekday at 18:00`) and, for the first card, says to enable the job
  right after creation.
- Domain-specific only: no generic drink-water / zodiac / tech-news examples.
  Cover daily patrol, weekly recap, and at least one deliverable push when the
  workflow supports it.
- Keep each string under ~120 characters.

Allowed `icon_name` values:

`zap`, `list-todo`, `file-text`, `activity`, `trending-up`, `presentation`,
`cpu`, `server`, `wrench`, `message-square`, `book-open`, `globe`, `mail`,
`terminal`, `hard-drive`, `heart`, `user`, `sparkles`.
