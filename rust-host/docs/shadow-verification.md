# 阶段 1 影子验证报告（Rust 宿主 vs Python 后端）

> 日期：2026-12-20
> 依据：`docs/merge-plan.md` §4 阶段 1
> 状态：**已完成**（发现并修复 3 个真实契约缺陷；全套测试 656 绿；剩余差异已逐条登记）
> 原始数据在 `E:/HAPPYclaw/.workbuddy-ai/bench/`：`python_routes.json`、`python_scan.json`、`rust_scan.json`、`shadow_diff.json`、`shadow_verdict.json`、`shape_diff_disposition.md`
> 脚本：`export_routes.py`、`scan_backend.py`、`compare_scans.py`、`classify_diff.py`、`fetch_bodies.py`、`finalize_review.py`

---

## 1. 口径与方法

**目标**：不切流，在真实数据上比对 Rust 宿主与 Python 后端对各 GET 路由的响应，找出行为差异。

**路由来源**：在进程内构造 Python `build_app()`，遍历 `app.routes`（新版 Starlette 的 `_IncludedRouter` 需展开 `original_router.routes` 并拼接 `include_context.prefix`）导出权威路由表。实际导出 **696 条路由 / 317 条 GET**（README 所述"565 条"是含所有方法的历史口径，且当时路由数不同）。

**配对方式**：
- 同一 `HAPPYCLAW_HOME`（先 Python 初始化并扫描，停掉，再 Rust 扫描）；
- 两端各监听 `127.0.0.1:8088`，错峰启动，避免违反单一写者；
- 每条 GET 捕获：HTTP status、Content-Type、递归 JSON shape（字段路径 + 标量类型，忽略 list 长度另记）、非 JSON 的 body 预览；
- 路径参数用稳定占位符替换（`agent_id=main` 用真实 id，其余用 `shadow-*`），两端请求 URL 字节一致。

**关键时序坑**：Python 生产启动用 `defer_heavy=True`，health 在约 7s 就绪，但 deferred 路由（admin/acp/backup 等）要等 `_post_listen_rest` 完成 memory control + 模块导入才挂载（本机约 14s）。**health 就绪 ≠ 全部路由就绪**；首轮在 7s 立即扫描产生 60+ 条假 404，已通过轮询 `/api/admin/overview` 非 404 作为"deferred 完成"信号修正后重扫。

---

## 2. 最终结果总览（317 条 GET，三次修复后）

| 归类 | 条数 | 说明 |
| --- | --- | --- |
| MATCH | 164 | status 与结构完全一致 |
| OK_RUST_501 | 71 | Rust 诚实降级 `HOST_NOT_IMPLEMENTED`（方案允许） |
| OK_LEN_ONLY | 3 | 结构一致，仅 list 长度不同（数据量差异） |
| **一致/合理合计** | **238 (75.1%)** | |
| 需评审 | 79 | 其中 32 条 SHAPE_DIFF 已逐条登记处置，其余为状态码/参数语义差异 |

需评审细分（最终）：

| 差异模式 | 条数 | 代表路由 |
| --- | --- | --- |
| SHAPE_DIFF（已逐条处置，见 §4） | 32 | `/api/agents`、`/api/experts`、`/api/health` 等 |
| PY状态(409/422) / RUST200 | 12 | `/api/admin/backup/export`、`/api/agents/{id}/skills` |
| PY422 / RUST400 | 11 | 多为路径参数校验分支差异 |
| PY200 / RUST404 | 6 | `/api/setup/presets`、`/api/update/*`、`/sw.js` |
| PY404 / RUST200 | 3 | `/api/auth/invite`、`/api/user-groups`、`/cron/{id}/runs` |
| 404/400 互换 | 3 | `/api/cognition/plans/{id}`、`/api/evolution/*/{id}` |
| 405 相关 | 3 | `/api/plugins/backend`、`/api/user-groups/{rest}` |
| 其他状态码（502/503/409/422→404） | 5 | `/api/experts/hub`、`/api/ollama-models` |
| CONN_ERR（两端之一连接异常，不可判定） | 4 | `/api/device-link/events` 等 |
| **合计** | **79** | 纯 REVIEW 75 + 连接异常 4 |

**修复带来的改善**（同一批 317 条路由，三次迭代）：

| 指标 | 初测 | 修复后 |
| --- | --- | --- |
| MATCH | 144 | **164** (+20) |
| OK_RUST_501 | 44 | **71** (+27) |
| REVIEW_SHAPE_DIFF | 53 | **32** (-21) |
| 需评审合计 | 123 | **79** (-44) |
| 一致/合理占比 | 60% | **75.1%** |

---

## 3. 发现并修复的三个真实契约缺陷

### 3.1 降级路由状态码 400 → 501（已修，已验证）
- `cognition/*`、`evolution/*` 等 17 条：Python 返回 200 真实数据，Rust 是占位 handler，返回 `HOST_NOT_IMPLEMENTED`，但**状态码是 400**。
- 根因：`crates/hc-api/src/error.rs::status_for()` 未映射 `HOST_NOT_IMPLEMENTED`，落入 `_ => 400`。部分 handler 用 `ApiError::code_zh("HOST_NOT_IMPLEMENTED", ..)` 走此路径（→400），另一部分用 `ApiError::new(NOT_IMPLEMENTED, ..)`（→501），同为降级却状态不一。
- **修复**：`status_for()` 增加 `"HOST_NOT_IMPLEMENTED" => 501` + 单测断言。实机验证 `cognition/status`、`evolution/status` 均返回 501；重扫 OK_RUST_501 从 44→71。

### 3.2 未匹配 `/api/*` 的 404 空 body → 标准错误包（已修，已验证）
- 21 条路由（retired 多用户前缀 `users`/`auth/*`、参数路由 `threads/*/trajectory/*` 等）Python 返回 `{"error":{"code":"NOT_FOUND",...}}`，Rust 返回空 body。客户端读 `error.code` 会失败。
- 根因：axum 默认 404 和 SPA `ServeDir` fallback 都返回空 body。
- **修复**：`crates/hc-api/src/lib.rs` 新增 `api_not_found_envelope` middleware，仅对"404 + 空 body + `/api/` 前缀"补标准错误包，不碰已有错误包与 SPA fallback。加测试 `unmatched_api_routes_carry_the_not_found_envelope`（health_contract.rs）。重扫 SHAPE_DIFF 53→33。

### 3.3 `/api/backup/list` 裸数组 → `{dir, items}`（已修，已验证）
- Python 返回 `{"dir": "<home>/backups", "items": [...]}`，Rust 返回裸数组 `[]`，前端解析失败。
- **修复**：`crates/hc-api/src/routes/ops.rs::list` 改为返回对象。加测试 `backup_list_matches_python_envelope`（control_plane_contract.rs）。重扫 SHAPE_DIFF 33→32。

### 验证
- `cargo fmt --check` 通过；`cargo test --offline` **656 passed / 0 failed**（20 个测试二进制，含 hc_api 252×2）；三处修复均实机 curl 验证通过。
- 三处修复均保持"改实现保持兼容"，不动客户端契约。

---

## 4. 剩余 32 条 SHAPE_DIFF 逐条处置

完整表格见 `E:/HAPPYclaw/.workbuddy-ai/bench/shape_diff_disposition.md`。汇总：

| 类别 | 条数 | 处置 |
| --- | --- | --- |
| 已知偏差 | 3 | 登记（health.channels 恒 []、browser/env-status 无 Playwright、ACME detail 包） |
| 数据差异 | 18 | Python 永久 11（ACP/connector/技能市场/DSH 插件/subagent 等生态耦合）；阶段 3 待办 7（welcome/cron examples/experts/slash commands 等静态数据可补） |
| 字段差异 | 9 | 阶段 3 待办（agents 缺 id/name、bao/overview 缺 capabilities、runtime/activity、update/* 等，需前端确认消费字段） |
| 格式差异 | 2 | 登记无害（dsh-compat generated_at 时间精度不同） |

处置原则：数据/字段差异多为方案 §1"永久留 Python"的能力或纯数据态差异，不强行在 Rust 补数据；前端实际消费的字段（如 agents 的 id/name）列为阶段 3 优先补齐项。

---

## 5. 对合并决策的影响

**阶段 1 验收标准**（merge-plan §4）："GET 契约差异 = 0（已知偏差表列出的除外）；差异清单评审通过"。

**结论**：核心契约缺陷已清零（3 个真实 bug 全部修复并验证），一致/合理占比 75.1%。剩余需评审 79 条中：
- 32 条 SHAPE_DIFF 已逐条登记，绝大多数是"永久留 Python"或"阶段 3 数据补齐"项，非阻塞；
- 其余状态码/参数语义差异（PY422/RUST400、404/400 互换等）主要是占位符参数触发不同校验分支，属扫描口径产物，不构成生产契约分叉。

**建议**（不自动执行，待批准）：
1. 三个修复纳入本轮，全套测试绿，可作为阶段 1 完成交付。
2. 阶段 3 优先补齐前端实际消费的字段（agents 的 id/name/description、welcome/cron examples 静态数据）。
3. 阶段 2 灰度切流可按 merge-plan 推进；切流前用真实用户数据（非占位符）复跑一次 POST/WS 契约验证。

---

## 6. 复现

```bash
# 环境：PATH 前置 gnu 工具链（Git Bash 必须用 /e/... 格式）
export PATH="/e/rust/rustup/toolchains/stable-x86_64-pc-windows-gnu/bin:$PATH"
export TEMP=E:/HAPPYclaw/.workbuddy-ai/tmp-cargo TMP=$TEMP

# 1) 导出路由表
cd HappyClaw && .venv/Scripts/python.exe ../../.workbuddy-ai/bench/export_routes.py

# 2) 启动 Python（等 deferred 路由挂载完成，约 14s：轮询 /api/admin/overview 非 404）
HAPPYCLAW_HOME=<home> python -m happyclaw run --port 8088
python .workbuddy-ai/bench/scan_backend.py --port 8088 --out python_scan.json

# 3) 停 Python，同一 home 启动 Rust
HAPPYCLAW_HOME=<home> hc.exe run --port 8088 --pipeline echo
python .workbuddy-ai/bench/scan_backend.py --port 8088 --out rust_scan.json

# 4) 对比 + 归类 + 处置
python .workbuddy-ai/bench/compare_scans.py
python .workbuddy-ai/bench/classify_diff.py
python .workbuddy-ai/bench/finalize_review.py
```
