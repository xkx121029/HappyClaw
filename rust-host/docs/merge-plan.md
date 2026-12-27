# 两版后端合并方案（基于实测）

> 状态：**已合并为单一最终版本**（2026-12-27 用户批准收敛）：阶段 0/1/2/3 验证完成，开发默认入口已切到融合后端（launcher → `hc` → Python sidecar），旧独立仓库 `projects/happyclaw-rs` 已归档；阶段 2/3 报告见 `stage2-verification.md`、`stage3-verification.md`
> 范围：**单一仓库** `projects/HappyClaw`——Python 智能核（`src/happyclaw`）+ Rust 宿主（`rust-host/`）+ launcher（`tools/happyclaw-launcher`）；原独立 `projects/happyclaw-rs` 已于 2026-12-27 归档到 `E:/HAPPYclaw/.archive/2026-12-27-happyclaw-rs/`。详见 `E:/HAPPYclaw/docs/backend-file-merge-2026-12-21.md`
> 依据：`docs/rewrite-plan.md`、`docs/implementation-report.md`、`docs/perf/*.md`、`E:/HAPPYclaw/.workbuddy-ai/bench/result_*.json`（本机配对实测）
> 硬约束：单一写者、同一 home、契约不分叉、任一阶段可回滚

---

## 0. 为什么现在可以合并

两件事在本轮完成，使合并从"设计假设"变成"可执行"：

1. **Rust 后端恢复可构建**：修复了 12-19 新增 `cognition_evolution.rs` 引入的 26 个编译错误，`cargo fmt/check/build/test` 全绿（test 252+ 用例 0 failed）。此前 README 的"399 绿"已过时，现在名副其实。
2. **配对实测给出确凿收益**（本机 Windows / E 盘 iSCSI，各 3 轮取中位，同一 home 模板、51 表 1 agent）：

| 指标 | Rust (echo / sidecar) | Python (venv) | 倍率 |
| --- | --- | --- | --- |
| 冷启动 → health | **576 / 573 ms** | 7480 ms | ≈13× |
| 热启动 → health | **695 ms** | 7457 ms | ≈11× |
| 进程 RSS 峰值 | **21 MB** | 159 MB | ≈7.6× |

> 口径说明：Python 测的是 venv 源码运行（非 PyInstaller 打包版）；打包版文档基线冷 health 为 9.84–26.14s，更慢。Rust sidecar 的 21MB **只含宿主**——真实 turn 会按需拉起 Python 子进程，那 150MB+ 仍会出现，只是被延迟/隔离。首帧未测：Python 侧无模型配置，无法产生与 Rust echo 对等的真实帧。

**结论**：Rust 在"宿主启动 + 常驻内存"上的优势是真实的；但智能核心不可迁移。因此合并形态是 **Rust 做壳、Python 做核**，不是全量替换。

---

## 1. 目标架构与能力归属

```
客户端(dashboard/CLI/手机) ──HTTP/WS──> hc (Rust 宿主, 8088)
                                          │
                                          ├─ 控制面：agents/threads/cron/settings/认证/备份/TLS
                                          │   └─ 唯一 DB 写者 (<home>/happyclaw.db, SQLite WAL)
                                          │
                                          └─ TurnPipeline ──NDJSON──> Python sidecar
                                                                       ├─ harness (LangGraph)
                                                                       ├─ memory / gateway / browser
                                                                       └─ DSH (Node, 独立)
```

| 能力 | 归属 | 依据 |
| --- | --- | --- |
| HTTP/WS 边界、认证授权、CORS/TLS 终止 | **Rust** | 实测启动/内存收益；安全面 |
| SQLite 控制面、迁移执行、单写者 | **Rust** | 崩溃一致性；schema 已逐字节对齐 |
| cron 调度壳、进程/端口/单实例锁、sidecar 监管 | **Rust** | 调度可靠性；替代 uvicorn 生命周期 |
| 静态资源、上传落盘、SPA 兜底、备份归档 | **Rust** | 转发层无收益；已实现 |
| LangGraph 状态图 / tool 循环 / HITL 恢复 | **Python 永久** | 语义与上游库版本耦合，重写即分叉 |
| 记忆抽取 / 向量检索 / OCR | **Python 永久** | 与 embedding 强耦合 |
| IM 通道协议、Chrome CDP / 桌面自动化 | **Python 永久** | SDK 只在 Python/Node 生态 |
| DSH 插件兼容层（ESM） | **Node 永久** | 插件作者写 JS/TS |
| dashboard / 手机端 UI | **不重写** | 只消费 `API_PROTOCOL=2` 契约 |

**明确不做**：全量替换 Python、零依赖单二进制、DB 格式革新、多租户改造、UI 重写。

---

## 2. 合并的三个前置条件（当前状态）

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | Rust 可构建、测试全绿 | ✅ 本轮完成 |
| 2 | 路由契约对齐（Python 有而 Rust 404 = 0） | ✅ 已完成（565 条对齐） |
| 3 | 回滚开关可用 | ⚠️ 半完成：Rust 侧 `HAPPYCLAW_HOST=python` → exit 3 已实现；**launcher 尚未接线** |

第 3 项是本次合并要补的核心工程缺口（见 §4 阶段 0）。

---

## 3. 合并总原则

1. **单一写者**：`happyclaw.db` 任一时刻只有一个写者。Rust 是唯一写者；sidecar 写请求必须经协议帧由宿主代写。
2. **同一 home**：两边读同一 `HAPPYCLAW_HOME`，只靠启动命令切换，数据零迁移。
3. **契约不可分叉**：路由路径、WS 帧名、`API_PROTOCOL=2`、错误码以 Python 侧为准；Rust 不允许"顺手改名"。
4. **能力诚实**：无 Python 实现的能力返回 `501 HOST_NOT_IMPLEMENTED`（当前 80 处），不 404、不伪造数据。
5. **每阶段可回滚**：阶段结束必须实测"删 Rust 二进制、Python 启动"仍正常，数据无损。

---

## 4. 分阶段切流计划

### 阶段 0：接线 launcher（1 个工程项）

**目标**：把现成的 `tools/happyclaw-launcher` 从"只启动 Python"升级为"按开关选 Rust / Python，并按退出码自动回退"。

**改动点**：
- launcher 读取 `HAPPYCLAW_HOST`（`rust` 默认 / `python` 强制回退）；
- `--backend` 支持 `hc.exe`，检测到 `HAPPYCLAW_HOST=python` 或 Rust 退出码 **3** 时，自动改用 `python -m happyclaw` 重启；
- 保留现有 `HAPPYCLAW_READY` 行、`--chat-ready` / `--liveness-only`、信号转发、退出码透传；
- 增加一条启动日志：`backend=rust|python pipeline=sidecar|native`，便于排障。

**验收**：
- `HAPPYCLAW_HOST=rust` → 起 `hc.exe`，READY 行在 1s 内出现；
- `HAPPYCLAW_HOST=python` → 直接起 Python，READY 约 7.5s；
- 模拟 Rust 启动失败（错误 HOME）→ launcher 捕获 exit 3 → 自动回退 Python 且数据无损。

### 阶段 1：影子验证（只读，不改生产入口）

**目标**：在真实数据上验证 Rust 宿主读到的内容与 Python 一致，不切流。

**做法**：
- 用同一 `HAPPYCLAW_HOME` 同时（错峰）启动两边到不同端口，如 Python 8088、Rust 18088；
- 对 565 条 GET 路由做配对请求，断言 JSON shape 一致（重点 health / agents / threads / settings / providers / knowledge / cron / backup 列表）；
- 记录差异清单，逐条归类：真数据不一致 / 空态字段差异 / 501 合理差异。

**验收**：GET 契约差异 = 0（已知偏差表 `README.md §5` 中列出的除外）；差异清单评审通过。

### 阶段 2：灰度切流（按用户/按机器 opt-in）

**目标**：让 Rust 成为默认入口，但保留显式回退。

**做法**：
- 打包形态：`hc.exe` 成为入口，Python wheel 作为 sidecar 依赖随包安装；
- 灰度顺序：内部机器 → 自愿用户 → 默认；
- 开关优先级：`HAPPYCLAW_HOST=python` > `config.json` 的 `host` 字段 > 默认 `rust`；
- 首次启动自检：`hc doctor` 报告 sidecar（Python 轮子）可用性，缺失时明确报错而非静默降级。

**验收**：
- 全量 e2e（dashboard 主流程：登录态→agents→发消息→流式→刷新历史）在 Rust 宿主下通过，与 Python 逐帧 diff 一致；
- 长稳：连续 turn、并发 turn、sidecar 反复重启无泄漏/孤儿进程；
- 回滚演练：任一灰度机切回 Python，数据零迁移、首屏正常。

### 阶段 3：能力收口（持续）

**目标**：把 501 清单里"有实际收益且可迁移"的项逐步补成真实现，其余永久留 Python。

**优先补齐**（宿主层、收益明确）：
- 自动备份定时排程（当前 `scheduled` 恒 false，宿主内无 cron 接管）；
- usage xlsx 导出、providers 预设（纯数据处理，无 Python 生态依赖）。

**永久留 Python**（不投入）：
- 插件装载 / DSH / SkillHub、ONNX/Ollama 下载与试跑、OCR 远端、ACME 签发、bridge 协议、voice、自更新、LangGraph 状态机。

**验收**：每补齐一项，补一条契约对等测试；501 清单随实现同步更新，不留"假成功"。

### 阶段 4：默认形态收敛

**目标**：新产品安装默认 Rust 入口，Python 仅以 sidecar 形态存在。

**验收**：
- 全新机器：安装 → 首次启动 → 发消息 → 重启，全程无手工步骤；
- 安装包体积有预算并被 CI 断言（sidecar Python 运行时声明与校验）；
- 卸载/回滚路径文档化。

---

## 5. 回滚设计

| 场景 | 机制 | 数据影响 |
| --- | --- | --- |
| Rust 启动失败 | launcher 检测 exit 3 → 自动起 Python | 无（同一 DB） |
| Rust 运行中能力缺失（501） | 用户不可见时保持；可见时提示切 Python | 无 |
| 主动回退 | `HAPPYCLAW_HOST=python` 或删 `hc.exe` | 无 |
| 迁移失败 | 单写者 + 事务，回滚到迁移前水位 | 无 |

**铁律**：任一阶段结束时，必须实测"删 Rust 二进制、Python 启动"仍正常——这是回滚成本的验收线。

---

## 6. 验收指标（Go / No-Go）

| 指标 | 基线（Python） | 目标（Rust 宿主） | 实测/预期 |
| --- | --- | --- | --- |
| 冷启动 → health | 7480 ms | < 1 s | ✅ 已实测 576 ms |
| 热启动 → health | 7457 ms | < 1 s | ✅ 已实测 695 ms |
| 宿主 RSS 峰值 | 159 MB | < 40 MB | ✅ 已实测 21 MB |
| GET 契约差异 | — | 0（偏差表除外） | 阶段 1 验证 |
| e2e 逐帧 diff | — | 一致 | 阶段 2 验证 |
| 回滚演练 | — | 数据零迁移 | 每阶段验证 |

---

## 7. 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| LangGraph checkpoint 不一致 | checkpoint 由 Python 独占；宿主不解析/不缓存/不改写 |
| 流式帧错位 | 帧名/顺序以 Python 录制为准；`seq` 单调；逐帧 diff |
| sidecar 崩溃 | 退避重启 + 快速失败 + 5s 强杀 + 进程组回收孤儿 |
| 双写竞争 | 单写者 + 租约；sidecar 写请求统一走宿主 |
| 回滚切不回 | 同一 schema + 同一 home + 每阶段回滚演练 |
| 受限环境无 Python | 安装器显式声明依赖；`hc doctor` 报告 sidecar 可用性 |

---

## 8. 下一步（待批准后执行）

1. 实现阶段 0 的 launcher 接线（唯一新代码工程项）；
2. 跑阶段 1 的 565 条 GET 配对扫描，产出差异清单；
3. 根据差异清单决定是否进入阶段 2 灰度。

**本方案不自动执行任何切换**——所有阶段均以批准为前提，且每步可独立回滚。

---

## 9. 收敛执行记录（2026-12-27，用户批准）

用户指令：「把两个版本合并出一个最终版本，只保留这一个」。本轮执行：

1. **单一源码树**：`projects/HappyClaw`（Python 核心 + `rust-host/` + launcher）为唯一源码；旧独立仓库 `projects/happyclaw-rs` 归档至 `E:/HAPPYclaw/.archive/2026-12-27-happyclaw-rs/`（不再出现在 `projects/`）。
2. **默认开发入口切到融合后端**：`Makefile` 新增 `build-launcher` / `build-fused` / `run-fused`；`make dev-backend` 与 `make dev` 改走 `run-fused`（`happyclaw-launcher` → `hc run --pipeline sidecar`，`HAPPYCLAW_SIDECAR_CMD` 指向仓库 `.venv` 的 Python）；`HAPPYCLAW_HOST=python` 仍回退 Python 宿主（rollback 契约不变）。
3. **文档同步**：`README.md` / `README_CN.md` 的「Rust 宿主集成（可选）」改为「融合后端（最终形态）」；`rust-host/README.md` 去掉旧独立仓库路径与过时约束。
4. **验证**：见 `E:/HAPPYclaw/docs/backend-final-2026-12-27.md`。

仍待后续（不阻塞单一最终版）：桌面壳 / PyInstaller 打包入口切到 `hc` + sidecar 运行时；Rust 宿主中仍返回 `501 HOST_NOT_IMPLEMENTED` 的接口按阶段 3 清单继续补齐或永久留 Python。
