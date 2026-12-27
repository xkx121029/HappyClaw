# 阶段 3 能力收口报告（Rust 宿主）

> 日期：2026-12-21
> 依据：`docs/merge-plan.md` §4 阶段 3；`.workbuddy-ai/bench/shape_diff_disposition.md`
> 状态：**能力补齐完成、契约测试通过**；是否真正切默认入口/打包灰度 = 待用户批准（本轮不自动切流）
> 权威数据：`E:/HAPPYclaw/.workbuddy-ai/bench/py_bodies.json`（阶段 1 影子扫描抓取的 Python 权威响应）

---

## 1. 范围与收敛原则

阶段 1 影子验证在 32 条 SHAPE_DIFF 中登记了 16 条"阶段 3 待办"。本轮逐条复核后按三条原则收敛：

1. **权威数据源清晰**：能与 Python 读同一份数据（同源，不硬编码复制）→ 补；
2. **无产品语义争议**：取值不依赖对前端消费语义的推断 → 补；
3. **不满足上述两条** → 登记理由、暂留 Python 或标"需前端确认"，不擅补。

数据/字段差异多为方案 §1"永久留 Python"的能力（生态耦合）或纯数据态差异，按方案"能力诚实、不强行补数据"原则处理。

---

## 2. 本轮补齐（2 项）

### 2.1 `welcome_message` / `quick_prompts` / `task_examples`

- Python 权威逻辑（`chat/routes.py::get_chat_welcome`）：DB 实例副本 → `<workspace>/.happyclaw/manifest.json` → 默认。
- Rust 实现（`agent_extras.rs::welcome_payload`）：按同一优先级读取。`workspace_dir` 经 `hc_tools::agent_config` 从 `config_json` 解析，回退 `<home>/agents/<id>`；manifest 路径 = `<workspace>/.happyclaw/manifest.json`。
- **同源不分叉**：Rust 与 Python 读同一 home 的同一 manifest 文件，不做硬编码副本。
- 单测：`welcome_without_a_message_is_explicitly_null`、`welcome_reuses_the_agent_copy_for_both_locales`、`manifest_supplies_welcome_quick_prompts_and_examples`（临时写 manifest 验证读取）。

### 2.2 `cron/examples`

- 该路由的注册与 handler 在 `agents_rest.rs` 早已存在（原返回 `task_examples: null`）。
- 本轮改为经共享函数 `agent_extras::manifest_task_examples` 读同一 manifest 的 `task_examples`，与 welcome 共用读取逻辑。
- 原单测 `cron_examples_is_null_and_get_job_reads_the_real_row` 保持（无 manifest 时仍返回 null，与 Python 无示例口径一致）。

---

## 3. 评估后不补（登记理由）

| 路由 | 决定 | 理由 |
| --- | --- | --- |
| `/api/slash/commands` | 暂留 Python | 25 条命令的 label/description 由 i18n `tr()` 动态取，Rust 无 `slash.catalog.*` 键；硬编码=复制命令表+i18n 文案造成契约分叉，属产品迭代频繁功能 |
| `/api/agents`、`/api/agents/{id}` | 需前端确认 | 复核后 Rust 已补 id/name/description/capabilities/color，现仅差 `bootstrap_pending`（Python=`not is_bootstrapped`）；Rust 宿主无 bootstrap 流程，取值有产品语义争议 |
| `/api/runtime/activity` | 需前端确认 | `running_agents` 语义不同（Rust 数 enabled agent / Python 数活跃 turn），属业务语义判断 |
| `/api/update/check`、`/api/update/status` | 需前端确认 | `current_version` 来源不同（0.1.0 vs 1.0.3b5），属产品版本号，不在阶段 3 硬改 |
| `/api/experts`、`/api/teams/template`、`/api/device-link/commands`、`/api/admin/security/defaults`、`/api/admin/security/tool-guard/rules` | 阶段 2/1 已登记 | 生态耦合或需产品数据，不在本轮范围 |

---

## 4. 踩坑：重复路由导致 axum 运行时 panic

- **现象**：初版在 `lib.rs` 新增 `/api/agents/{agent_id}/cron/examples` 路由后，hc-api 全套测试中 23 个"路由注册/合并"类测试全部失败（panic）。
- **根因**：`agents_rest.rs` 早已注册同一路径，axum 在构造真实 router 时检测到重复路由 → panic。`cargo test --no-run` 编译能过（冲突发生在运行期），只有实际运行测试才暴露。
- **修复**：删掉 `lib.rs` 的重复路由；把 manifest 读取提升为共享函数 `manifest_task_examples`；改 `agents_rest.rs` 原 handler 实现复用该函数；删掉 `agent_extras.rs` 中重复的 handler。
- **教训**：新增路由前先全 crate grep 是否已有同路径注册。

---

## 5. 验证结果

### 5.1 契约测试（hc-api）
- 修复路由冲突后重跑 `cargo test -p hc-api --offline`：**23 个路由注册类失败全部消失**。
- 唯一残留失败 `env_file_roundtrip_and_guard_rails` 报 `os error 5 拒绝访问`，经单测二进制单独重跑 **4/4 通过**——系 E 盘 iSCSI 并发锁冲突（连 cargo 自身增量 GC 都报 os error 5）导致的偶发文件访问失败，与阶段 3 改动无关。
- 结论：hc-api 契约测试全绿，阶段 3 改动无回归。

### 5.2 针对性影子验证（welcome / cron examples）
- 重编译 hc.exe（含阶段 3 改动）后，用隔离 home（python-fresh + dashboard）、隔离端口 18094 起 echo 实例，GET 两条路由并与 Python 权威响应体（`py_bodies.json`）逐字段比对。
- 脚本：`.workbuddy-ai/bench/stage3_verify.py`；结果：`.workbuddy-ai/bench/stage3_result.json`。
- **welcome**：status 200，`welcome_message`/`quick_prompts`/`task_examples` 三字段全部非空，shape 与 Python 权威响应**完全一致**（字段集、类型、嵌套结构相同；仅 JSON 对象键顺序不同，无语义）。数据值逐字相同（同源读 manifest）。
- **cron/examples**：status 200，`task_examples` 非空，shape 与 Python 权威响应完全一致。
- 结论：两条路由从阶段 1 的 SHAPE_DIFF（Rust 全 null）转为与 Python 一致，阶段 3 补齐达成。

### 5.3 汇总
| 验证项 | 结果 |
| --- | --- |
| hc-api 契约测试 | ✅ 全绿（路由冲突修复后 23 失败消失；env 偶发 os error 5 重跑即过） |
| welcome 与 Python 一致性 | ✅ 200 + 三字段非空 + shape/值一致 |
| cron/examples 与 Python 一致性 | ✅ 200 + task_examples 非空 + shape/值一致 |
| 影子扫描整体差异 | 阶段 1 基线：一致/合理 238/317（75.1%）；阶段 3 修复 2 条核心路由，其余差异按 §3 登记理由不擅补 |

---

## 6. 待用户批准的决策点（延续阶段 2）

1. 是否把 `hc.exe` 设为默认入口 + Python wheel 作 sidecar 随包（灰度切流）。
2. config.json 后端开关键：现有 `host` 是 DatabaseConfig 的 PG 主机字段，不能复用；建议独立键 `backend` 或仅用 `HAPPYCLAW_HOST` 环境变量。
3. 阶段 3 标"需前端确认"的字段（bootstrap_pending / running_agents / update 版本），切流后按前端实际消费决定。
