# Tasks — Dashboard 兼容端点聚合

对应 `spec.md`。按顺序执行，每步完成即勾选。

1. [x] `crates/hc-api/Cargo.toml` 增加 `hc-native.workspace = true`，确认 `cargo build --offline` 仍通过。
2. [x] 新增 `routes/providers.rs`：`list_providers`、`resolved_models`、`get_active_model`、`put_active_model`；含 `mask_api_key` 与单测（掩码 3 种长度、resolved 过滤 embedding/rerank/disabled）。
3. [x] 新增 `routes/preferences.rs`：GET/PATCH，`users.locale` + `settings` KV `prefs.<id>`；含默认态与往返单测。
4. [x] 新增 `routes/plugins.rs`：`GET /api/plugins` → `[]`；单测。
5. [x] 新增 `routes/agent_extras.rs`：skills/subagents/channels/welcome/history-migration/status；含未知 agent 404 与 welcome 空/非空两态单测。
6. [x] 扩展 `routes/compat.rs`：cron settings、channels plugin-kinds、connector-instances、voice/active、filesystem/defaults、slash/commands、phone-access、browser record-replay、admin tls、admin backup(list/auto/status)、admin observability、bao settings(GET/PATCH)、dsh-compat(status/slots)。
7. [x] `routes/mod.rs` 注册新模块；`lib.rs` 挂载全部路由并按语义选择 `get/patch/put`。
8. [x] `README.md` 更新「未实现/兼容空态」段（新增第 11 条）。
9. [x] `cargo fmt --check` → `cargo build --offline` → `cargo test --offline` 全绿。
10. [x] 停后台 Rust 宿主 → 重建 → 相同 HOME/端口 18088 重启。
11. [x] 逐路径探测 37 条接口全部 200；字段集合与 Python 8088 一致；5173 首屏加载后宿主日志仅剩 `/api/agents/main/session`（Python 同样 404）与新补的 dsh-compat（已实现）。
12. [x] 汇报：补齐清单 + 仍需 Python 的能力 + 偏差。

## 阶段二：全量聚合（`routes/extra/`）

13. [x] 搭骨架：`extra/mod.rs` + 7 个域文件（各自 `router()`），`lib.rs` 一次 merge，互不改路由表。
14. [x] `auth_users.rs`：13 条（MFA/passkey/OAuth/OIDC/LDAP 状态与配置、角色、邀请、用户组）。
15. [x] `agent_ops.rs`：11 条（`/agent/*` 旧前缀、skill-packages、proactive-care、workspace/tree、files）。
16. [x] `memory_meta.rs`：10 条（portable sources、stats counts/growth、daily/strong 真实读盘、storage check）。
17. [x] `content_meta.rs`：14 条（专家、团队、项目与线程、Bao overview/chat、subagent-catalog）。
18. [x] `knowledge_models.rs`：16 条（embedding/ocr、ONNX、Ollama、语音、搜索、决策/captcha/webauthn）。
19. [x] `plugins_connectors.rs`：15 条（market/DSH/UI capabilities、连接器、dsh-compat）。
20. [x] `admin_misc.rs`：22 条（安全、媒体、浏览器、桌面、ACP、device-link、config、版本、更新、技能包）。
21. [x] `parity.rs`：15 条收尾（Python 有而 Rust 缺的最后 19 个路径，含 MBTI 静态题库与 workspace/file 读盘）。
22. [x] `cargo fmt --check` / `build` / 全量 `test`：122 条 hc-api 单测 + 5 套集成契约全绿。
23. [x] 双宿主对照扫描 363 条 dashboard 路径：Rust 404 且 Python 非 404 的缺口从 19 降到 0
        （仅余 `/agents/1/workspace/file` 因占位 id 不存在、`/experts/hub/1` 因 Python 上游 502）。
24. [x] 浏览器全站巡视（主页/对话/专家/自动化/设置/手机/资源/控制）：无可见错误横幅、无 console error。

## 阶段三：写面聚合（`extra/*_writes.rs`）

25. [x] 路由审计：用 Python 的 `create_app()` 导出 565 条 method+path，与 Rust 静态路由表 +
       dashboard 的 384 条 `request()` 调用三方对照，得出真实缺口 143 条（Python 有、Rust 无、
       dashboard 会调用）。
26. [x] `agents_writes.rs`：26 条（记忆写盘/落表、技能包绑定与复制、cron run-now、发布专家、IM 通道 501）。
27. [x] `knowledge_writes.rs`：36 条（文档 CRUD/搬移/重命名、文件夹、头像、各类设置写入、MBTI、下载类 501）。
28. [x] `market_writes.rs`：37 条（projects/teams/skill-packages 全 CRUD、技能文件增删改、插件/市场 501）。
29. [x] `admin_writes.rs`：46 条（备份自动策略与执行、安全策略、媒体/langfuse/语音、user-groups CRUD、bridge/TLS/更新 501）。
30. [x] 读写一致性修复：`GET /admin/backup/auto`、`/admin/media-generation`、`/acp`、`/phone-access`、
       `GET /agents/{id}/proactive-care` 改为读写入方同一张表/同一把 KV 键。
31. [x] `cargo fmt` / `build` / 全量 `test`：175 条 hc-api 单测 + 全部集成契约（约 250 用例）全绿。
32. [x] 静态路由缺口复算：143 → 0（唯一残留是 `onnx-models/models/{*rest}` 通配对应
       `.../{model}/meta`，运行时用真实 id 实测 200，仅解析器无法等价识别）。
33. [x] 运行时 GET 对拍（Rust 18088 vs Python 8088，按 Python 路由表）：Rust 404 而 Python 非 404 = 0。

## 阶段四：页面级调用补齐（`extra/{platform,agent_config}_writes.rs`）

34. [x] 把提取范围从 `api/modules` 扩到整个 `dashboard/src`（含 `.tsx` 页面直调）：469 条 method+path，
       与 Python 路由表交叉后仍缺 51 条 → 补成 62 条（含别名）。
35. [x] `platform_writes.rs`：37 条（providers CRUD、storage-backends、filesystem 8 条、audit-log、技能包单文件）。
36. [x] `agent_config_writes.rs`：25 条（agent channels/skills 全 CRUD、mention-index、workspace 写入、cloud 10 条 501）。
37. [x] `GET /agents/{id}/{skills,channels}` 由占位空数组改为真实数据，路由仍在 `lib.rs` 单点注册（避免重叠 panic）。
38. [x] 全量 `cargo test`：200 单测 + 全部集成契约通过；`cargo build` 后启动宿主健康检查 200。
39. [x] 全 src 路由缺口复算：469 条 → 缺口 1（仅 `onnx-models/models/{*rest}` 通配与 `{model}/meta` 的
       解析器差异，运行时真实 id 实测 200）。

## 阶段五：Python 全路由表收尾（`extra/{agents,platform,content}_rest.rs`）

40. [x] 以 Python `create_app()` 的 565 条 method+path 为基准复算：仍有 155 条未注册（dashboard 不调用，
       但 Python 提供）→ 全部补齐。
41. [x] `agents_rest.rs` 65 条、`platform_rest.rs` 40 条、`content_rest.rs` 48 条；真实现 87 条、501 68 条。
42. [x] `:deprecate/:replace/:promote/:reject` 参数后缀改为 `{id}` + POST 后缀解析（与 Python URL 等价）。
43. [x] `GET /device-link/today` 改为读 `platform_rest` 写入的 `today-config.json`（读写闭环）。
44. [x] 全量 `cargo fmt` / `build` / `test` 全绿；宿主重启后 6 条「缺口」经逐条验证均为解析器差异
       （4 条后缀路由实测 501、1 条 retired catch-all、1 条 wildcard）。

## 阶段六：状态对齐（备份 / usage）

45. [x] 删掉 `POST /api/admin/backup/export` 的假 501：Python 该路径只有 GET，宿主交给 axum
       自动回 405，新增路由级单测断言方法不匹配而非「能力缺失」。
46. [x] 更正过时描述：`routes/ops.rs` 头注释与 README「未实现」表写明自动备份的**设置读写与立即执行**
       已真实实现（仅 cron 排程缺失，`scheduled` 恒 `false`）、usage 汇总已实现而 Excel 导出待 zip 依赖。




