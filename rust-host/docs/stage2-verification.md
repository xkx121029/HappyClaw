# 阶段 2 灰度切流验证报告（Rust 宿主）

> 日期：2026-12-21
> 依据：`docs/merge-plan.md` §4 阶段 2
> 状态：**验收验证通过**；是否真正切换默认入口/打包灰度 = 待用户批准（本轮不自动切流）
> 数据：`E:/HAPPYclaw/.workbuddy-ai/bench/stage2_result.json`
> 脚本：`E:/HAPPYclaw/.workbuddy-ai/bench/stage2_verify.py`

---

## 1. 范围与口径

阶段 2 的验收标准（merge-plan §4）有三条：

1. **e2e 主流程**：登录态 → agents → 发消息 → 流式 → 刷新历史，在 Rust 宿主下通过；
2. **长稳**：连续 turn、并发 turn、sidecar 反复重启无泄漏/孤儿进程；
3. **回滚演练**：切回 Python，数据零迁移、首屏正常。

**执行环境**：隔离 home（从 `python-fresh` 复制 + dashboard 构建产物）、隔离端口 18093(Rust)/18092(Python)、同一时刻只有一个后端进程（单一写者）、结束自动 taskkill 进程树。echo 管线无需模型。

**边界（如实声明）**：Python 侧未配置任何模型，无法产生与 Rust echo 对等的真实对话帧，因此 **"与 Python 逐帧 diff 一致"这一子项无法执行**——这与阶段 0 实测时你确认的"首帧跳过"口径一致。本轮 e2e 验证的是 Rust 宿主自身闭环的自洽性（帧序列 + 消息落盘 + 历史读回），不是跨端逐帧比对。

---

## 2. 验收结果

| 验收项 | 结果 | 证据 |
| --- | --- | --- |
| e2e 主流程 | ✅ 通过 | 帧序列 `token → done → turn_status(active:false)`；history 读回 2 条（user+assistant） |
| 长稳·连续 turn | ✅ 通过 | 5 轮连续 turn 全部回显正确 |
| 长稳·并发 turn | ✅ 通过 | 3 个 WS 并发 turn 全部回显正确 |
| 长稳·无泄漏/孤儿 | ✅ 通过 | 宿主 RSS 24.9→25.1 MB（Δ0.2MB）；进程数 3→3 稳定 |
| 长稳·sidecar 反复重启 | ✅ 通过（单测层） | `hc-sidecar/tests/supervisor.rs::crash_mid_turn_then_restart_recovers` + `per_turn_deadline_produces_a_timeout`（超时不杀进程） |
| 回滚·数据零迁移 | ✅ 通过（修复后） | Rust 写入 → Python 读回 2 条 → 切回 Rust 读回 2 条，三端一致 |
| 回滚·首屏正常 | ✅ 通过 | Rust / Python / 切回 Rust 三态 `GET /` 均 200 |
| 与 Python 逐帧 diff | ⛔ 未执行 | Python 无模型，无法产生对等真实帧（口径限制，非缺陷） |

---

## 3. 发现并修复的真实缺陷：跨后端历史不可见

### 3.1 现象
回滚演练中，Rust 宿主用 echo 管线写入一条消息后切到 Python，Python 的 `GET /api/agents/main/threads/{id}/history` 返回 **200 但 0 条消息**；切回 Rust 又能读到 2 条。DB 里 `thread_messages` 表确实有 2 行。

### 3.2 根因
`thread_messages.message_json` 是 migration 010 引入的**两端共享投影**。Python 用 LangChain `messages_from_dict` 解析该字段，要求 `{"type":"human|ai","data":{"content":...}}` wire 格式；而 Rust 宿主写入的是 `{"role":"user","text":...}`。实测 `messages_from_dict([{"role":"user","text":"..."}])` 抛 `KeyError: 'type'`，被 Python 的 `except` 吞掉并跳过该行 → 表现为"0 条历史"。

后果：用户在 Rust 宿主下的对话，回滚到 Python 后**历史不可见**——直接违反"数据零迁移"铁律。这是阶段 0/1 的 GET 影子扫描未覆盖的写后读路径（影子扫描只读既有数据，不产生 Rust→Python 的跨端写入）。

### 3.3 修复（改实现保持兼容，不动客户端契约）
在 `crates/hc-db/src/threads.rs::append_message` 内部统一归一化（一处覆盖所有 6 个调用点）：

- 若 `message_json` 已含 `type`（LangChain wire）→ 原样写入，不改写；
- 否则把 Rust 的 `role/text` 补齐为完整 LangChain wire（`human`/`ai`/`system` 映射），**同时保留** `role`/`text`/`error` 等原字段。

这样：
- Python 的 `messages_from_dict` 能解析（有 `type` + `data.content`）；
- Rust 的 `MessageRow::to_json()` 和 native `load_history` 继续读 `role`/`text`；
- 前端 dashboard 继续按 `role`/`text` 消费。

### 3.4 验证
- 新增 3 个单测：`rust_role_text_is_augmented_to_a_langchain_wire`、`existing_wire_is_not_rewritten`、`append_message_stores_a_cross_host_compatible_payload`，hc-db 18 测试全过。
- 全套 `cargo test --offline`：**20 个测试二进制、409 passed / 0 failed**（hc_api 252 + 各契约/单测；首次因慢盘缓存 `metadata stub` 报错，重跑即过，属环境坑）。
- 重新编译 hc.exe 后重跑阶段 2 验证：Python 从 0 条 → **2 条**，三端数据一致，回滚演练转绿。

---

## 4. 对合并决策的影响

阶段 2 的验收验证**全部通过**（逐帧 diff 子项受环境口径限制未执行）。加上阶段 0（launcher 接线+回退）、阶段 1（影子验证，一致/合理 75.1%，3 个真实缺陷已修），合并的技术前置条件已具备。

**本轮不自动切流**。真正改变生产形态的动作列为待批准决策点（见 §5）。

---

## 5. 待用户批准的决策点

1. **是否进入灰度切流**：让 `hc.exe` 成为默认入口、Python wheel 作为 sidecar 依赖随包安装。当前 launcher 已支持 `HAPPYCLAW_HOST` 选择在 Rust/Python 间切换，exit 3 自动回退已实测；但是否把默认值切到 Rust、何时切，属于产品决策。
2. **config.json 的 `host` 字段**（merge-plan §4 阶段 2 提到的开关）：当前 `config.json` 里 `host` 是 `DatabaseConfig` 的 PostgreSQL 主机字段（`config.py::parse_database_config`），**不能复用**为后端选择开关。建议用独立键（如 `backend: "rust"|"python"`）或仅用 `HAPPYCLAW_HOST` 环境变量，避免与数据库配置语义冲突——此项需确认后再实现。
3. **阶段 3 能力收口**：影子验证登记的 79 条待评审差异中，阶段 3 待办项（agents 字段、welcome/cron examples 静态数据等）尚未补齐，可在切流后按优先级推进。

---

## 6. 复现

```bash
# 环境：PATH 前置 gnu 工具链（Git Bash 必须用 /e/... 格式）
export PATH="/e/rust/rustup/toolchains/stable-x86_64-pc-windows-gnu/bin:$PATH"
export TEMP=E:/HAPPYclaw/.workbuddy-ai/tmp-cargo TMP=$TEMP

# 阶段 2 验证（隔离 home + 隔离端口，结束自动清理进程树）
E:/HAPPYclaw/projects/HappyClaw/.venv/Scripts/python.exe \
  E:/HAPPYclaw/.workbuddy-ai/bench/stage2_verify.py
# 结果 -> E:/HAPPYclaw/.workbuddy-ai/bench/stage2_result.json

# 单测（含跨端兼容断言）
cargo test -p hc-db --offline
```
