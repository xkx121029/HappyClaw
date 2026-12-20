# 任务清单（单人本地工具改造）

> 规则：每项先补/改测试，再改实现；完成一项发一次中文简报。

## 阶段 0：环境与基线

- [x] T0.1 依赖安装完成（系统 pip → `.venv`），`pytest --collect-only` 可跑
- [x] T0.2 记录基线：`pytest tests/unit -q` 结果、服务启动耗时、`/api/health` 响应时间
  - 2026-12-04 12:02 第十轮取得全量单测基线（xdist 分段方案），数据与归因见文末「巡检派单（2026-12-04 12:02）」；
    启动耗时与 health 基线沿用 T6.1 / T6.3 已有数据。

## 阶段 0.3：桌面壳首次启动（P0）

- [x] T0.3a `should_defer_control_plane_db` 恒 False（废弃标记），启动始终建库 + 迁移后再监听
- [x] T0.3b 全新 `HAPPYCLAW_HOME` 实测 `/api/health` 首次 200 耗时，写入简报（2026-11-20 冒烟：隔离实例冷启动约 10–15s 后 health 200，setup/status、agents 同批 200）
- [x] T0.3c 新增 `GET /api/runtime/activity`，返回 `{busy, counts, active_turns, terminal_sessions, running_agents, running_jobs, updated_at}`（`counts` 是桌面退出守卫实际读的契约）
- [x] T0.3d 确认 `setUnsavedContent()` / 新建会话快捷键对接点（前端已实现于 `Chat/index.tsx` L1054–1070），写入简报交前端线
- [x] T0.3e 监听后异步创建默认 `main` agent（fire-and-forget，失败只记日志，`HAPPYCLAW_DISABLE_DEFAULT_AGENT=1` 可关）
- [ ] **简报：桌面首次启动可用 + activity 接口**

## 阶段 0.4：QA 第一轮阻断项（P0 优先）

- [x] T0.4a `/api/setup/status` 固定 false，setup 写接口中文拒绝，不写 `happyclaw-login.txt`（P0-1）
- [x] T0.4b 全站去除 JWT 依赖，无令牌直进 200（P0-2）
- [x] T0.4c provider `api_key` 脱敏 + PATCH 忽略脱敏值 + 日志审计（P0-3）
- [x] T0.4d `/auth/me` 精简字段；`/user-groups/audience` 返回空；`/teams` 恢复专家团原实现（P1-4，已按拍板修正）
- [x] T0.4h WebSocket 允许空 token（10 处 `close(4001)` 改为按本机 owner 解析，有 token 仍兼容）
- [x] T0.4e agent payload 去掉 `user_id/visibility/group_ids`（P1-5）
- [x] T0.4f 无模型 agent 改 `created` + `setup_hint` 中文（P1-6）
- [x] T0.4g 备份默认 `include_chats=true`（P1-7）
- [ ] **简报：QA 七条逐条实际行为（请求 + 返回）**

## 阶段 0.5：交付主路径（最高优先级，先于 OOP 与设计吸收）

- [x] T0.3 `GET /api/health` 匿名可用（门禁移除后回归测试）
- [x] T0.4 `/api/auth/me` 返回 owner、`/api/auth/logout` 204，均不读 token
- [x] T0.5 `/api/sessions*`、`/api/tasks*`、`/api/preferences*` 无 token 直进 200（新增回归测试）
- [x] T0.6 `/api/setup/status` 固定 `setup_required=false`；setup 写接口中文拒绝
- [ ] **简报 0：交付主路径四条实际行为**

## 阶段 1：单用户身份（可独立验证）

- [x] T1.1 新增 `tests/unit/single_user/test_owner_identity.py`（解析顺序、空库自建、缓存、失败中文告警）
- [x] T1.2 实现 `src/happyclaw/infra/users/owner.py::OwnerIdentityService`
- [x] T1.3 接入 `SharedServices` 只读属性 `owner`，`server.owner_identity` 访问器
- [x] T1.4 重写 `api/deps.py`：`current_user` 恒 owner，`require_*` 恒放行，保留废弃 shim
- [x] T1.5 新增 `tests/unit/api/test_single_user_access.py`（无令牌 200）
- [x] T1.6 `jwt_auth` 只注入 `request.state.happyclaw_user`；`app.py` 移除 lockdown 挂载
- [ ] **简报 1：后端单用户跑通**

## 阶段 2：数据库迁移（可独立验证）

- [x] T2.1 新增 `tests/unit/db/test_migration_026_single_user.py`（旧库升级、幂等、失败保留原值）
- [x] T2.2 新增 `026_single_user_owner.sql` / `.pg.sql`
- [x] T2.3 `migrate.py` 增加 `_ensure_single_user_schema`，事务回滚 + 中文告警
- [ ] **简报 2：迁移脚本可用**

## 阶段 3：认证路由兼容壳

- [x] T3.1 `auth.py`：login/me/logout/captcha/改密/头像
- [x] T3.2 `users.py` / `user_groups.py` / `user_roles.py` / `invites.py`：读取单人化、写操作中文拒绝
- [x] T3.3 `auth_mfa/device/oidc/oauth/ldap`：禁用态 + 中文提示
- [x] T3.4a `test_jwt_auth_middleware.py` 重写为「单人访问」测试（无令牌 200、非法令牌忽略、/setup/status）
- [x] T3.4b 其余冲突测试待处理：`test_jwt_tokens.py`、`test_permissions_api.py`、`test_auth_flow.py`、`test_users_api.py`、`test_boundary_authz.py`、`test_setup_wizard.py`（2026-11-20 实测 6 个文件 63 passed / 14 skipped / 0 failed，多账号用例在单人模式下自动跳过）
- [ ] **简报 3：认证路径下线完成**

## 阶段 4：OOP 服务化（每模块一次简报）

- [x] T4.1 `BackupService`（`infra/backup/service.py`）+ 测试，router 改为调用服务 → **简报 4**（router 已用 `build_backup_service` DI）
- [x] T4.2 `UsageReportService`（`infra/usage/report.py`）+ 测试，router 简化 → **简报 5**（usage router 已用 `get_usage_service` DI）
- [x] T4.3 `StartupSelfCheck`（`infra/selfcheck.py`）+ `/api/health/selfcheck` → **简报 6**
- [x] T4.4 `LocalConfigService`（`infra/config_service.py`），收敛 `load_config` 调用 → **简报 7**
  - 2026-11-30 核对：服务已实现并被 `api/routers/backup.py` 注入 `BackupService`；
    未注入时 `get_auto_settings` 才回退直读 `config.json`（CLI/离线入口按需直读属预期）。
    验证：`pytest tests/unit/test_config_service.py tests/unit/backup -q` → 66 passed, 1 skipped。

## 阶段 5：单人友好能力

- [x] T5.1 备份完整性校验 `GET /api/admin/backup/verify`，恢复前自动校验（后端只读校验接口 + 前端恢复确认框接入：校验中/通过/失败阻断/不可得兜底，2026-11-20）
- [x] T5.2 启动自检输出中文摘要（端口/DB/目录/模型凭据/磁盘）
  - 2026-11-29：`StartupSelfCheck` 接入 `_boot_runtime`，监听绑定后在线程池执行，日志写中文摘要，
    异常项额外告警；自检失败只降级告警不阻断启动。`test_startup_selfcheck_logs_chinese_summary` 覆盖。
- [x] T5.3 用量接口单人化：`as_user` 忽略、`by_model` 可用、耗时字段确认（2026-11-20：移除 `as_user` 参数与 `resolve_user_scope`，两个多账号契约用例替换为单人契约用例，冒烟实测 `?as_user=999` 返回 200 且 scope 固定 owner）
- [x] T5.4 错误中文抽检：`grep` 扫描 `HappyClawError(` 的英文 message，用户可见的改中文
  - 2026-11-29：抽检结论——所有 `ErrorCode` 的对外文案统一走 `errors.<CODE>`，`HappyClawError.message`
    只是开发期兜底；缺口是 i18n 缺键时会把英文兜底直接抛给前端。
  - 实测缺口：`PLUGIN_TOOL_FORBIDDEN / PLUGIN_TOOL_BAD_ARGUMENTS / PLUGIN_TOOL_TIMEOUT / PLUGIN_TOOL_FAILED`
    四个插件工具错误码在前后端 zh/en 都没有条目，`tests/unit/i18n/test_errors.py` 两条用例因此是红的。
  - 已补四组双语文案（后端 `i18n/{en,zh}.json` + 前端 `locales/{en,zh}.json` 的 `apiErrors`）。
  - 顺带修掉品牌改名遗留：前端 `skills` 里仍是 `octop-assistant/octop_assistant` 两个键，
    与后端新 slug `happyclaw-assistant/happyclaw_assistant` 不一致，`test_skills` 红；已改名对齐。
  - 验证：`pytest tests/unit/i18n -q` → 86 passed, 0 failed（改前该目录 2 + 1 条红）。
- [ ] **简报 8：第一阶段完成**

## 阶段 6：第二轮后端优化（基线先行）

- [x] T6.1 性能基线：启动耗时、`/api/health`、`/api/agents`、`/api/usage/summary` P50/P95（无数据不动手）
  - 2026-11-29：venv 形态、已初始化 home、同机连续重启 3 轮（health / agents，ms）：
    46813 / 102171、16674 / 38568、9933 / 23562；中位 16674 / 38568。
    `/api/usage/summary`（等 `/api/agents` 200 后连测 5 次，ms）：368 / 26 / 45 / 107 / 63，中位 63。
  - 分段（第 3 轮，ms）：`process` 4463（解释器 233 / 包导入 4230）、`config` 3、`db` 810、
    `services` 2358、`build_app` 474、`listen` 902、`post_listen.imports_critical` 11117、
    `chat_ready` 12659（`since_process` 20574）、`catalogs.load` 1806、`runtime.knowledge` 2148。
  - 结论：health 的 9.9s 大头是冷读（同一导入热态仅 0.4s，`-X importtime` 375ms），
    agents 的 23.6s 主要等 `imports_critical`（11.1s）与 `catalogs.load`；本轮不做无基线支撑的改动。
  - 环境：19:30 改名后旧 `.venv`（`E:\HAPPYclaw\HappyClaw\.venv`）已不存在，本轮在
    `E:\HAPPYclaw\Octop\.venv` 用 uv + `vendor/happyclaw-libs` 重建；`pytest tests/unit/i18n` 86 passed。
  - 2026-11-30 04:20 复测（同一 `.perf/home-t61`、127.0.0.1:8099，`bench-startup.ps1` 三轮）：
    health / agents（ms）= 18019 / 34775、9352 / 24038、10579 / 27654，中位 10579 / 27654，
    与 11-29 基线（中位 16674 / 38568）同量级，`/api/health` 仍是 9–10s 档。
    结论：T6.4 的自检改动没有把启动拖慢；T6.2 值得动的仍是 `services` 与 `imports_critical`。
- [x] T6.2 启动优化：延迟导入/懒加载/连接池预热，给出改前改后数字 → **简报 9**
  （第四十轮 2026-12-11 收口：编辑点已穷尽（r23 / r34 / r37 三方一致），psycopg 候选回退不保留，见第三十七轮记录）
  - 下一轮切入点（依据 T6.1）：`post_listen.imports_critical` 11.1s 与 `catalogs.load` 1.8s
    只影响 `/api/agents` 与 `chat_ready`，不挡 `/api/health`；若要压 health 9.9s，
    先查 `services` 2.4s 与 `db` 0.8s 里是否有可后移的同步工作。任何改动需同窗口配对复测。
  - 2026-11-30 08:20 同窗口配对复测（`.perf/home-t61`、127.0.0.1:8099，`bench-startup.ps1`，
    记录在 `.perf/startup-bench4/5/6.jsonl`）：
    - 改前（bench4）health / agents（ms）= 9873 / 24552、8295 / 20353、8270 / 20452，中位 8295 / 20452；
      `chat_ready` 10035–12165，`catalogs.load` 2741–3252（日志里出现在 `chat_ready` **之后**）。
    - 结论一：`catalogs.load` 并不在 boot 路径上，而是第一次 `/api/agents` 请求触发（懒加载），
      所以 first-call 的 agents 才多付 2.7–3.3s。
    - 实验 A（`start_runtime` 里并行 `_prepare_runtime` + `ensure_catalogs`）：agents 中位
      20452 → 18987（-1.5s），但 `chat_ready` 10099 → 11792（+1.7s），把延迟从请求挪回启动，
      收益不成立，已回退。
    - 实验 B（`launch.py` 里与 `imports_critical` 并行 `ensure_catalogs`）：**直接死锁**，
      `_DeadlockError: deadlock detected by _ModuleLock('deepagents.backends.utils')` ——
      两个线程同时首次导入 harness/deepagents 的循环依赖链。该路径永久放弃，已回退。
  - 扫描成本拆解（独立进程探针，热态）：`ExpertCatalog.refresh` 49ms、`SubagentCatalog.refresh` 1482ms。
    后者扫 `infra/agents/subagents/library` 下 490 个 md（6.3 MB）且 en/zh 各解析一遍。
    **下一轮唯一低风险切入点**：在 `SubagentCatalog.refresh` 里先解析目标 locale，
    仅对缺失 slug 回退 FALLBACK_LOCALE（当前无条件双解析），预期砍掉约一半（~0.7s）；
    改完必须用 bench 同窗口配对（agents 首个请求）复测，无 0.5s 以上收益即回退。
  - 硬约束：不得再尝试「catalog 扫描与 harness 导入并发」，Python 模块锁会死锁。
  - 2026-11-30 12:20 落地一项（`startup-bench7/8.jsonl`）：
    - 原建议「按目标 locale 单解析」**不成立**：`SubagentCatalog.refresh` 必须把 en/zh
      合并进同一份目录供 `/api/agents` 与提示词注入使用（`contents/names/descriptions`
      按 locale 存），扫描时没有「当前请求 locale」可依赖。该方案作废。
    - 改为换解析器：`infra/utils/frontmatter.py` 解析 frontmatter 时优先用
      `yaml.CSafeLoader`（libyaml），无 libyaml 时自动退回 `SafeLoader`，语义不变。
    - 同一窗口实测（490 个 md，热态）：frontmatter 解析 1033ms → 172ms；
      `SubagentCatalog.refresh` 中位 1940ms → 908ms（5 次，省约 1.03s）。
    - 启动 bench 前后各 3 轮（health / agents，中位）12756 / 29350 → 9764 / 22841。
      但改前那组含 20.8s / 38.9s 高噪音样本，health 也「快了 3s」（本次改动不碰 health），
      故启动级数字只能算方向一致，不能全归因；以热态 refresh 数据为准。
    - 验证：`pytest tests/unit/utils tests/unit/skills tests/unit/i18n tests/unit/test_selfcheck.py -q`
      → 238 passed, 4 skipped。
  - 2026-11-30 16:45 再落地三项（探针 `.perf/probe-services-db.py` 同窗口前后对照，bench9）：
    - 根因一：迁移回填 `_backfill_agent_profile_from_config` 懒导入 `agents.settings.profile`，
      但该包 `__init__` 急切导入 acp/langfuse/media_generation → 拉起 harness+httpx（~1.7s），
      使 `run_migrations` 在 schema 已最新时仍耗 1.3s。修复：`settings/__init__.py` 改
      PEP 562 惰性导出（全仓消费方均直接导入子模块，无包级导入，行为不变）。
    - 根因二：`repos/sessions.py` 模块级 `from happyclaw_gateway.models import ChannelSubject`
      触发 gateway 包 `__init__` → aiohttp（冷 ~1.8s）。修复：导入延迟到 `to_channel_subject()`
      内，类型注解走 `TYPE_CHECKING`。
    - 根因三：`repos/sso.py`/`user_roles.py` 模块级 try-import psycopg（venv 已装则实付 ~0.9s）
      且 captcha 经 `sso/__init__.py` 急切 `SsoService` 拉起 sso.service→argon2/rich。
      修复：psycopg 收敛到 `repos/_base.py` 惰性 `is_pg_unique_violation`；`sso/__init__.py`
      改惰性导出（同样无包级消费方）。
    - 探针（home-t61，3 轮中位）：`db.migrate` 1271→65ms、`import.db_services` 2020→594ms、
      预监听合计（factory+migrate+services 全段）3.97s→1.89s。captcha/jwt 段数字上升属
      重型导入从回填路径挪回各自段内实付，总账下降为准。
    - 端到端 bench（`.perf/startup-bench9.jsonl`，3 轮中位）health/agents = 6912/21173ms，
      对比 bench8（12:20）9764/22841：health -2.9s。窗口不同有噪声，以探针分段数据为准。
    - 验证：`pytest tests/unit/{db,api,single_user,auth,users,utils,i18n} tests/unit/test_selfcheck.py -q`
      → 1152 passed, 16 skipped；ruff check/format 对全部改动文件全绿。
    - 附带产出：`.perf/probe-services-db.py`、`.perf/probe-migrate-profile.py` 两个只读剖析
      探针，后续分段归因可直接复用。
  - 2026-11-30 20:20 落地一项（`.perf/startup-bench10-base.jsonl` / `startup-bench10-after.jsonl` 同窗口配对）：
    - 根因：`server.start()` 监听前 `boot_from_services()` → 导入 `captcha.verify`，其模块级
      `import httpx` 冷读约 0.76s（`-X importtime`：verify 段 808ms、httpx 760ms），而 httpx
      只在真正远程校验时才用得上，预监听路径没有其他消费者。
    - 修复：`verify.py` 把 httpx 与 `httpx.Timeout` 延迟到 `ensure_captcha()` 的网络分支内。
    - 探针（`probe-services-db.py`）：`services.captcha_boot` 842→73ms；
      `-X importtime`：`happyclaw.infra.auth.captcha` 1.39s→0.62s。
    - 启动 bench（3 轮中位）：health 7270→5858ms（-1.4s）、agents 20722→18754ms（-2.0s）。
    - 验证：`pytest tests/unit/auth/test_captcha_* tests/integration/test_captcha_api.py` 64 passed；
      `pytest tests/unit/api tests/unit/single_user` 462 passed / 10 skipped；ruff check/format 全绿
      （`.venv` 未装 mypy，本轮未跑类型检查）。
  - 2026-12-02 17:45 落地三项路由延迟导入（`startup-bench11-base/after.jsonl` 同窗口配对）：
    - 归因修正：`api.common.workspace`→harness→langchain 的 19.4s 已在 critical 批支付，
      deferred 不重复计；`agent_files` 的 20s 也不是真实增量。16:15 无争用暖启基线
      （home-t63-a）：imports_critical 17.2s、post_listen.imports 17.5s、chat_ready 20.1s；
      deferred 窗口主要由 agent_mcp 链（约 10s）、mfa/webauthn（约 5s）、gateway（约 3s）、
      docx（约 1.2s）构成。
    - 改动：`agent_mcp.py` 的 protocol / service 导入分别移入 `agent_mcp_post()` / `_service()`；
      `users.py` 的 `MfaService` 移入 `_row_to_dict()` / `admin_reset_mfa()`；`settings.py`
      的 webauthn load/save 导入移入对应 GET / PUT 函数。类型注解走 `TYPE_CHECKING`，
      `infra/agent_mcp/__init__.py` 未动，业务调用与返回契约不变。
    - 启动 bench（3 轮中位）：health 12249→11623ms（-626ms），agents 38113→36873ms
      （-1240ms）；chat_ready 22969→21896ms（-1073ms）。imports_critical 中位
      18131→18849ms（+718ms），本项不声称改善 critical 段。
    - deferred 补测（同一 home-t63-a，改前 16:15 / 改后 17:44 各一次）：
      post_listen.imports 17.5s→15.31s（-2.19s），改后 `/api/health` 200。
      该段不是同窗口多轮配对，只作方向佐证；预计的 10–15s 收益没有实现。
    - 保留判定：paired agents -1.24s、health -0.63s 均超过 0.5s 硬阈值，deferred 单项亦同向，
      故保留；但幅度接近启动噪声，不能夸大为 deferred 大头已消除。
    - 验证：`pytest tests/unit/agent_mcp tests/unit/auth tests/integration/test_agent_mcp_gateway.py -q`
      → 246 passed；`pytest tests/unit/users -q` → 62 passed, 1 skipped；
      ruff format/check 对三个路由全绿，git diff --check 无空白错误。
    - 剩余候选：qcc 的 mcp 模块级导入、gateway 链、doc_edit；下一轮先用改后 importtime
      重查 agent_mcp / mfa 是否仍被其他 deferred 路径拉起，再决定编辑点，继续禁止并发 harness 导入。
- [x] T6.3 并发与资源：多标签/多端口/长跑测试，连接与内存回收，给出数据 → **简报 10**
  - 2026-12-02 08:40 首个节点（隔离实例 `.perf/home-t61`、127.0.0.1:8098，只读采样脚本
    `E:\HAPPYclaw\.perf\probe-runtime-resources.py`；注意 `.venv\Scripts\python.exe` 是启动器壳，
    真实解释器在子进程，采样必须合计子进程，只测父进程会得到 4MB/1 线程的假数据）：
    - 冷启动：`/api/health` 首次 200 为 9.2s；`/api/agents` 监听后延迟挂载，首个 200 约 25.8s
      （挂载完成后单次 4.5s）。与 T6.1 基线同量级，本轮不做改动。
    - 重复请求（每轮 100×health + 60×agents，连续三轮）：RSS 225.8 → 260.5 → 272.7 → 273.3 MB，
      第三轮仅 +0.6MB 已趋平；线程恒 28；句柄 330→331。判定为一次性预热，不是泄漏。
    - 并发（8 路共 200 次 health）：0 失败、3.47s 完成；RSS +3.8MB、线程 28→30、句柄 331→339。
    - WS（`/api/agents/main/chat/ws`，10 次建连/断开）：10/10 建连成功；结束后线程 30→27、
      句柄 339→336，无累积。
    - 附带观察（交 T6.2）：首启第一次 `/api/health` 实际耗时 1.9–3.0s，远高于热态 p50 14–37ms，
      时间窗正好与监听后的 deferred 导入重叠，是用户打开页面时的首个体感延迟。
    - 未做：小时级长跑与多端口并用压测；本轮只证明短时重复/并发没有泄漏。
  - 2026-12-02 17:17 关闭（`.perf/longrun-t63-samples.jsonl`，60/60 分钟，双隔离实例
    `home-t63-a/b`、127.0.0.1:8096/8097，双 WS 常挂 + 每分钟 health/agents 突发）：
    - RSS：a 271.4→274.4MB（第 8 分钟后趋平），b 244.6→274.2MB（第 7 分钟后趋平）；
      总增量 +3.0/+29.6MB，均为一次性预热，未见持续线性增长。
    - 句柄：329→320 / 335→324（峰值 329/335）；线程：28→21 / 29→22；均无累积。
    - WS：双实例各 opens=1、reconnects=0、60 分钟常连；请求错误总计 0。
    - 末分钟延迟：health p50 25.5/27.9ms、agents p50 27.4/30.9ms，p95 均 ≤40.2ms；
      与首分钟同量级（b 首分钟 health max 668ms 属启动预热，末分钟 max 38.9ms）。
    - 判定：内存趋平、句柄/线程下降，连接与请求无泄漏；T6.3 数据充分，关闭。
- [ ] T6.4 稳定性：异常退出、断电、SQLite 损坏自愈 + 中文提示；备份恢复完整性校验 → **简报 11**
  - 2026-11-30：先补「损坏可见」再谈自愈。`StartupSelfCheck` 新增只读项「数据库完整性」：
    `PRAGMA quick_check` 探测 `paths.db`，损坏时输出中文摘要（含文件路径与「先从备份恢复」建议），
    文件不存在视为首启、超过 512 MB 跳过扫描，不改写任何数据。
  - 同一轮修掉两个既有 bug（真实启动才暴露，单测用 MagicMock 时看不到）：
    1. `_check_home_dir` / `_check_disk_space` 读 `paths.home`，`PathLayout` 只有 `root`
       → 自检在 `_boot_runtime` 线程里抛 `AttributeError`，被 `logger.exception` 吞掉，
       T5.2 的中文摘要实际上从未落盘。
    2. `_check_database` 调 `pool.connection()`，连接池只有 `connect()`
       →「数据库」项恒红。
  - 验证：`pytest tests/unit/test_selfcheck.py -q` → 9 passed（新增 4 条：正常库 / 伪造损坏文件 /
    缺文件 / 真实 `PathLayout` 回归）。隔离实例冒烟（`.perf/home-t61`，127.0.0.1:8098）：
    `GET /api/health/selfcheck` 200，返回 6 项含「数据库：连接正常」「数据库完整性：quick_check 通过」；
    启动日志出现「启动自检 4/6 通过，异常项：备份目录, 模型配置」（该测试 home 本来没建备份目录、没配模型）。
  - 未做：自动隔离并重建库（会改动用户数据，需先拍板）。
- [x] T6.5 架构收尾：剩余隐式全局状态收敛（`PluginRegistry` 等）→ **简报 12**
  - 2026-12-03 20:10 审计关闭：`PluginRegistry` 属 `happyclaw-harness 1.0.14` 的类级单例
    （`.venv/Lib/site-packages/happyclaw_harness/plugins/registry.py:80-96`），按 AGENTS.md
    「行为归库方」不在本仓重写；仓内其余模块级状态为有界进程缓存（TTL / 硬上限 / 随 apply 重建），
    唯一未设上限的两个任务字典已记录待拍板，详见下方第七轮。
- [x] T6.6 错误可读性全量收口 → **简报 13**（残余 `{exc}` 插值漏口已在第八轮收口）
  - 巡检续做（2026-12-01）：上轮在途的 channels.py 英文报错收口为半截，本轮扫完 `api/routers`
    全部用户可见英文 `detail=`：channels / mbti / memory / ollama_models / onnx_models /
    agent_tools / skill_packages / skills/hub / subagents / update / desktop/settings，
    共约 40 条改为中文。
  - 5xx 原始异常泄露收口：channels（QR/creator 共 7 处 `{exc}`）、ollama（`str(api_exc)` /
    `{api_exc}` 共 3 处）改为中文通用提示，异常保留在 `logger.exception` 服务端日志；onnx
    新增模块 logger 记录 `RuntimeError` 后返回中文提示，不再把 `str(exc)` 直接抛给前端。
  - 验证：全树 grep `detail=` 不含中文字符的用户可见条目 = 0；ruff check/format 对本轮触碰文件
    通过（update.py / agent_tools.py 的 I001/F401/UP017 为 HEAD 既有，非本轮引入）；
    `pytest tests/unit/api` 逐节点绿（channels 节点 481 passed、mbti/memory/models 节点
    463 passed；agent_tools/skill/hub/subagents/update/settings 节点验证中）。
  - 未做：`detail=str(exc)` 动态透传（skills/hub 市场错误等）需单独审计服务层异常文案是否已
    中文化；硬编码中文 → `errors.*` i18n key 迁移属更大重构，不在本收口范围。
  - 巡检补验证（2026-12-01 12:15）：上轮「验证中」的节点已补跑——
    `pytest tests/unit/api/test_acl_gate_coverage.py tests/unit/api/test_update_router.py
    tests/unit/api/test_update_store.py tests/unit/test_selfcheck.py -q` → 38 passed；
    `pytest tests/unit/i18n -q` → 96 passed（含 11-30 新增 4 个 locale 契约测试文件）。
    T6.6 收口工作至此全部验证完毕。
  - 巡检审计（2026-12-01 12:15）：全树 `detail=str(exc)` 共 39 处、8 个文件，分类如下：
    - 受控领域错误（约 26 处，需核对服务层 message 语言）：`CloudError`（cloud.py ×9）、
      `SkillHubMarketError/PackageError/PackageTooLarge/MarketTimeout/SkillPackageError/
      SkillAlreadyExistsError`（skill_packages.py ×8、skills/hub.py ×9）。
    - 裸异常高风险（约 13 处，几乎必然英文泄露）：`except Exception`（cloud.py SDK ×7、
      ollama_models.py ×4、connectors/oauth.py ×2、skill_packages.py ×1）、`RuntimeError`
      （tls.py ×1、onnx_models.py ×1）、`json.JSONDecodeError`（oauth.py ×1）。
    - 下一轮建议顺序：先收 13 处裸异常（中文通用提示 + `logger.exception` 留痕，与上轮
      channels/ollama 同一模式），再逐文件核对 26 处领域错误的 message 语言；每项先补测试再改实现。
  - 裸异常收口（2026-12-01 20:20，本轮）：13 处裸异常已全部改中文通用提示 + `logger.exception`
    服务端留痕，原始异常不再进响应体。
    - `cloud.py` 新增模块 logger；6 处 `except Exception`（地域/实例/监控/批量监控/集群趋势/启停操作）
      由 `f"...失败: {exc}"` 改为固定中文提示。
    - `ollama_models.py` 4 处：manager 导入失败（503）、删除模型失败（400）、服务重启/启动失败（503）
      改中文；`models_dir` 非法（400）不再回传 `ValueError` 英文原文。
    - `onnx_models.py`：`_http_from_value_error` / `_http_from_runtime` 保留 400/409/503 分流逻辑，
      detail 改中文（“模型不在本地嵌入目录中…”/“本地嵌入组件尚未就绪…”），异常写 `logger.warning`。
    - `tls.py`：`RuntimeError` 兜底分支（非 already-in-progress）改中文，`logger.exception` 留痕。
    - `connectors/oauth.py` 2 处回调页：不再把 `str(exc)` 塞进 HTML，改用
      `connector.oauth.callback_token_exchange_failed/save_failed` 的可操作中文文案（en/zh 同步改，
      去掉 `{detail}` 占位），异常仍走 `logger.exception`。
    - 顺带修一条**既有红用例**：`tests/integration/test_onnx_models_api.py` 仍断言英文
      `"not downloaded"`，与实际 409 中文 detail 不符，改为断言「尚未下载」。
      同文件 `test_oauth_callback_escapes_error_html` 因回调页不再回显异常原文，改为只在
      `error` 查询参数分支断言转义，异常分支断言 payload 不出现。
    - 验证：`ruff check/format` 对 5 个改动路由全绿；`pytest tests/unit/i18n
      tests/unit/api/test_ollama_service_default.py tests/integration/test_onnx_models_api.py -q`
      → 111 passed, 1 skipped；`pytest tests/integration/test_connectors_api.py -q`（--basetemp 到 E 盘）
      → 全绿；`pytest tests/unit/i18n tests/unit/api -q` → 553 passed, 10 skipped。
    - 环境提示：C 盘仅剩 0.01GB，pytest 默认 tmp 落在 C 盘会报 `database or disk is full`，
      集成测试统一加 `--basetemp=E:\HAPPYclaw\.perf\pytest-tmp-N`，并非代码问题。
    - 未做（下一轮）：`skill_packages.py` / `skills/hub.py` 共 17 处 `str(exc)` 属受控领域错误，
      但服务层 message 本身是英文（`skillhub_market.py` / `skill_archive.py`），需先给
      infra 侧加双语文案或由路由统一映射，属独立改动；`probe_local_model` 返回的
      `ok:false, error` 仍为英文（`/onnx-models/test`、`/api/knowledge-bases/onnx-test` 展示）。
  - 巡检核对（2026-12-02 04:20）：上一段「未做」两项已在工作区完成，只是没记台账：
    `skillhub_market.py` 新增 `skill_market_failure_message()` 统一中文文案，
    `skill_packages.py` / `skills/hub.py` 的 17 处 `str(exc)` 改为该映射 + `logger.warning`；
    `probe_local_model` 的 `ok:false, error` 也已全部中文化。本轮回看验证：
    `pytest tests/unit/i18n tests/unit/api -q` → 553 passed, 10 skipped。
  - 巡检续做（2026-12-02 04:40）：技能导入失败的 `reason` 不再回传异常原文。
    - 新增 `skill_import_failure_reason()`：`SkillPackageError` / `ValueError` /
      `RuntimeError` / 网络类异常各映射一句中文原因，原始异常只进 `logger.warning`。
    - `skill_packages.py`（包内导入）与 `skills/write.py`（工作区导入）共 8 处
      `reason=str(exc)` 全部替换；响应体不再出现压缩包条目、URL、解析器细节。
    - 验证：新增 `tests/unit/skills/test_skill_import_failure_reason.py` → 5 passed；
      `pytest tests/integration/test_skills_api.py -k outside_skill_root` → 1 passed；
      `pytest tests/unit/i18n -q` → 96 passed；`ruff check` + `ruff format` 全绿。
    - 未做：`skillhub_market.py` 下载层的英文异常文本仍会进日志，这是预期留痕，不进响应体。

## 阶段 7：参考资料沉淀（单人化收口后，需先拍板）

- [x] T7.1 确认 token 估算方式（本仓库无字符估算；阈值在 `happyclaw-harness`）→ 只写简报，不改代码
- [ ] T7.2 阅读 `deepseek-harness` 工具护栏报告，选 1–2 个低风险点（建议：输出 schema 校验、执行前 checkpoint），实施前说明改哪/影响/回退
- [ ] T7.3 文档类改动（README/说明）只写简报，交文档线落盘；`docs/` 不由本线修改

## 验证命令

```powershell
# 环境入口（2026-11-29 重建）：仓库内 .venv，项目本体走 PYTHONPATH
$env:PYTHONPATH = "E:\HAPPYclaw\Octop\src"
& "E:\HAPPYclaw\Octop\.venv\Scripts\python.exe" -m pytest tests/unit/single_user tests/unit/db tests/unit/api -q
$env:HAPPYCLAW_HOME = "E:\HAPPYclaw\.perf\home-t61"
& "E:\HAPPYclaw\Octop\.venv\Scripts\python.exe" -m happyclaw run --host 127.0.0.1 --port 8099
```

## 巡检派单（2026-12-02 12:20）：两条线下一轮任务

> 巡检结论：上一轮两条线均已在工作区完成并停在验证通过的节点——后端线 T6.6 错误文案收口
> （12-02 04:40 完成技能导入 reason 中文化）、前端线文案本地化 + a11y 守卫增强（08:24 最后写入）。
> 巡检复测全绿：`pytest tests/unit/i18n -q` → 96 passed；dashboard `npx tsc -b` → 0 错误；
> `npx vitest run src/a11y.guard.test.ts` → 9 passed（含新增 toast/error-fallback 两条守卫）。
> 自 08:43 起全仓无新写入，判定空闲，派下一轮如下。仍保持本地工作区，不提交、不推送、不动他人未提交改动。

### 后端线下一轮（阶段 6 续，按序执行）

- [x] T6.3 续：小时级长跑 + 多端口并用压测，补齐 T6.3 关闭所需数据 → **简报 10（2026-12-02 17:17 完成）**
  - 复用 `E:\HAPPYclaw\.perf\probe-runtime-resources.py` 思路（只读采样，`.venv\Scripts\python.exe`
    是启动器壳，RSS/线程/句柄必须合计子进程）。隔离实例（独立 `HAPPYCLAW_HOME` + 独立端口）跑 ≥1h：
    周期 health/agents 采样，期间两个端口同时挂 WS 建连。
  - 产出：长跑 RSS/句柄/线程曲线与判定（泄漏 / 趋平 / 一次性预热）；完成后 T6.3 关闭。
  - 约束：全程只读测量，不改采集链路与业务代码；无基线数据不下结论。
  - 结果：60/60 分钟样本完整，双实例零错误、零 WS 重连，RSS 趋平、句柄/线程无累积；
    详细曲线与判定见上方 T6.3 主项，T6.3 已关闭。
- [x] T6.2 续：首启第一次 `/api/health` 1.9–3.0s 的 deferred 导入窗口（12-02 08:40 附带观察移交项）
  - 先用 `-X importtime` 定位监听后 deferred 导入中可后移项，改前改后 bench 同窗口配对
    （沿用 T6.2 硬约束：不得并发 harness 导入，无 0.5s 以上收益即回退）。
  - 结果（2026-12-02 17:45）：三处路由延迟导入完成，paired agents 中位 -1.24s、
    health -0.63s，deferred 单次 17.5→15.31s；达到保留阈值但低于预期，详细数据、
    验证与剩余候选见上方 T6.2 主项，T6.2 总项继续开放。

### 前端线下一轮（体验打磨续）

- [x] placeholder 硬编码英文收口：现存 55 处 `placeholder:\s*"[A-Za-z]`（2026-12-02 巡检 grep 口径，
  已排除 test 与 locales 目录）→ **巡检续做完成（2026-12-02 16:40）**
  - 甄别结果：对象字面量形式 50 处（constants.ts 11 + useStorageBackends.tsx 39）之外，
    JSX 属性形式 `placeholder="…"` 另有 38 处（15 个文件），两种形式合计 88 处全部逐一甄别，
    **全部为凭证/端点格式样例**（sk-…、AKIDxxx、https://api.openai.com/v1、devices/+/in、
    low/medium/high 枚举值等），无一条可翻译引导文案 → 全部豁免，零迁移。
  - 豁免留痕：`a11y.guard.test.ts` 新增 `PLACEHOLDER_EXAMPLE_LEDGER` 逐值登记（88 值、17 文件、
    逐文件注明豁免理由），两个 schema 文件（constants.ts / useStorageBackends.tsx）头部补注释；
    新增守卫用例 `input placeholders are localized or documented format examples`（先测后改，
    断言 found ⊆ documented，新值或新文件必须迁移 i18n 或补台账）。守卫同时覆盖 `.ts` 文件
    （原 `sourceFiles()` 只扫 `.tsx`，constants.ts 是 `.ts`，旧口径会漏）。
  - 验证：`npx vitest run src/a11y.guard.test.ts` → 10 passed（含新守卫，台账首跑即零漏值）；
    `npx tsc -b` → 0 错误；`pytest tests/unit/i18n -q`（--basetemp 落 E 盘）→ 96 passed。
- [x] locale 死键清理收尾核对：复跑 `pytest tests/unit/i18n -q` 确认 parity/placeholder/usage
  三类契约测试仍绿、无残留引用 → 96 passed（2026-12-02 16:33），上一轮死键清理无残留。

## 巡检派单（2026-12-03 01:20）：空闲后第三轮

> 巡检结论：上次实质写入停在 12-02 17:29（后端 T6.2 三处路由延迟导入）与 16:19（前端
> placeholder 台账），两条线均空闲 6 小时以上。`happyclaw-vue`（vite 5399）属另一条线，本轮未触碰。
> 后端 18080 实例仍在跑（PID 23620），未重启、未终止。

### 后端线本轮

- [x] T8 回归复修：单人化文案守卫实际为红，按台账重新落地
  - 证据：`pytest tests/unit/i18n/test_error_copy_single_user.py -q` → **2 failed / 2 passed**；
    backend-en 7 条、backend-zh 5 条命中「联系管理员 / contact an administrator / ask an administrator」。
    `src/happyclaw/i18n/{zh,en}.json` 的 mtime 为 12-02 20:21 但 `git status` 无改动，
    台账 T8 记录的改动不在工作区（非本轮引入，来源不再追查）。
  - 修复 15 条：连接器 `cli_missing` ×4、LDAP ×4（统一「目录账号登录已停用」）、
    token/agent quota ×4（改「在本机设置中调整额度」）、`stream_errors.stream_stall` ×1、
    `memory_storage.postgres` ×2、`KNOWLEDGE_FEATURE_DISABLED` ×2、`WEBAUTHN_*` ×4
    （后端 en 两条 `An administrator …` 与前端文案对齐为中性表述）。
  - 验证：`pytest tests/unit/i18n -q` → **96 passed**（耗时 4 分 41 秒，E 盘冷读）；
    全树 grep 三条禁用措辞 → 0 命中。
- [x] T6.2 续：`workspace` 路由的 `doc_edit`/`docx` 延迟导入
  - 证据：12-03 00:27 重新抓取的 `-X importtime`（`.perf/importtime-deferred-2.txt`）中，
    deferred 独有项含 `happyclaw.infra.utils.doc_edit` 11.37s、`docx` 11.14s；
    全仓只被 `api/routers/workspace.py` 模块级导入。
  - 改动：`workspace.py` 的 `DocConverter` 改为 `TYPE_CHECKING` 注解，
    `get_doc_converter` 移入 `_ensure_editable_doc()` 与 `write_file()` 函数内。
  - 验证：`import happyclaw.api.routers.workspace` 后 `'docx' in sys.modules is False`
    （改前为 True）；`ruff check` + `ruff format --check` 全绿；
    `pytest tests/unit/utils/test_doc_edit.py tests/unit/api/test_workspace_io_path.py
    tests/unit/api/test_workspace_tree_entries.py -q` → **19 passed**（115.78s）。
  - 未跑：`tests/integration/test_workspace_api.py`；`npx tsc -b` 与 `vitest` 本轮受 E 盘 I/O 停顿影响未出结果。
  - 未声称启动收益：本轮没有同窗口 paired bench，按 T6.2 硬约束只记为「导入图已收窄」，
    启动耗时收益待下一轮配对复测。

### 前端线本轮

- [x] 设置页残留多账号文案收口（模型编辑弹层 / 技能包）
  - `ModelListEditor` 删掉「分组使用 + 默认所有人可用…管理员不受限制」标题与 hint 区块，
    只保留已固定输出「本机只有你一个使用者」的 `ResourceVisibilityFields`；
    `index.module.less` 同步删除因此无引用的 `.modelVisibilityBlock/Title/Hint` 三条规则。
  - `resourceVisibility.label`：谁可以使用 → 可见范围 / Visibility；
    `groupAccessHint` 改为本机可见表述（仍被两处已不渲染的 Collapse 传入，避免残留矛盾文案）。
  - `skillPackages.allowDownloadHint`：去掉「其他用户 / 创建者和管理员」，改为「本机不能导出为 ZIP」。
  - 验证：`pytest tests/unit/i18n -q` → **96 passed**（含 dashboard 键集合/占位符/引用守卫）；
    `esbuild` 解析改动后的 `ModelListEditor.tsx` → exit 0（语法通过）；`git diff --check` 无空白错误。
  - 卡点：`npx tsc -b` 与 `npx vitest run ...ModelListEditor.test.tsx` 在 E 盘 I/O 停顿下
    分别 40 分钟无输出、30 分钟停在 RUN 横幅（进程 CPU 仅个位数秒），本轮未取得结果，
    下轮先补跑这两项再确认前端节点收口。
- 下一轮候选（未做，需拍板）：Home 图表 7–10px 微标签是否统一到 12px；
  `adminUsers` 剩余角色/头像键是否迁到中性命名空间。

## 巡检派单（2026-12-03 04:05）：空闲后第四轮

> 巡检结论：上次实质写入停在 12-03 01:21（前端 ModelListEditor 校验脚本），两条线空闲约 2.7 小时，
> 按台账遗留项派下一轮。仍保持本地工作区，不提交、不推送，未触碰 `happyclaw-vue` 那条线。

### 后端线本轮

- [x] T6.4 续：备份恢复完整性校验（损坏备份不得覆盖在线库）
  - 改动：`system_archive.py` 新增只读 `probe_sqlite_integrity()`：`as_uri()?mode=ro` 打开 +
    `PRAGMA quick_check`，不建 -wal/-shm、不改写归档；超过 512MB 跳过扫描并记日志。
    `restore_system_backup()` 在解包拿到 `db_path` 后、任何写库动作（含 `restore_sqlite_into_pool`）
    之前校验，损坏即抛 `SLASH_BAD_ARGS` + 中文提示「尚未改动任何数据，请换用其他备份」。
    postgres 归档走 `pg_restore`，不适用 SQLite 探测，保持原样。
  - 验证：`pytest tests/unit/backup/test_system_archive.py -q` → **32 passed**（新增 3 条：
    健康库返回 None、伪造损坏文件返回问题描述、损坏备份恢复前拒绝且在线库原有行仍在）；
    `pytest tests/unit/api/test_backup_verify.py test_backup_route_prefixes.py
    test_backup_restore_rehydrate.py -q` → **8 passed**；ruff check / format --check 两文件全绿。
  - 未做：`verify_backup`（恢复前预检）仍只看归档成员清单，未做库级 quick_check；在线库损坏后
    自动隔离重建属于会改动用户数据，仍需拍板。

### 前端线本轮

- [x] 补跑上一轮卡点（tsc + vitest），确认第三轮前端节点收口
  - `npx tsc -b` → exit 0（无输出）；`npx vitest run src/a11y.guard.test.ts` → **10 passed**
    （含新增 toast / error-fallback / placeholder 台账三条守卫）。
  - `npx vitest run ...ModelListEditor.test.tsx` 首跑 1 条超时（20s 上限，同环境 setup 耗时 266s），
    用 `--testTimeout=90000` 复跑 → **2 passed**（13.2s / 4.4s）。判定为 E 盘 I/O 慢导致的超时，
    非逻辑回归；该用例不涉及本轮删掉的可见性区块。
- 下一轮候选（不变，仍需拍板）：Home 图表 7–10px 微标签是否统一到 12px；
  `adminUsers` 剩余角色/头像键是否迁到中性命名空间。

## 巡检派单（2026-12-03 08:02）：空闲后第五轮

> 巡检结论：上次实质写入停在 12-03 04:47（本轮台账），两条线空闲约 3.2 小时，按台账遗留项派下一轮。
> 后端 18080 实例（PID 23620）仍在跑，未重启、未终止；5399 属 `happyclaw-vue` 另一条线，本轮未触碰。
> 仍保持本地工作区，不提交、不推送、不删除文件。

### 后端线本轮

- [x] T6.4 续：`/api/admin/backup/verify` 增加归档内库级 `quick_check`（清单齐全 ≠ 库可用）
  - 改动：`system_archive.py` 新增 `probe_archive_sqlite_member()`：把归档成员流式解到
    归档同盘的临时目录（`scratch_dir=archive.parent`，避开系统临时盘），复用 `probe_sqlite_integrity()`
    只读 `quick_check`，返回前删除副本；成员超过 512MB 直接跳过并记日志。
    `service.verify_backup()` 在 manifest 与成员清单检查通过后，仅对 `database_driver == "sqlite"`
    追加该项，损坏时报 `备份内的数据库已损坏：…` 并置 `ok=false`；postgres 归档走 dump，不适用。
  - 验证：`pytest tests/unit/api/test_backup_verify.py -q` → **6 passed**（新增坏库用例；
    原 fixture 的假字节改为真实 SQLite，否则预检必然误报）；
    `pytest tests/unit/backup tests/unit/api/test_backup_restore_rehydrate.py
    tests/unit/api/test_backup_route_prefixes.py -q` → **67 passed, 1 skipped**。
    `ruff check` / `format --check` 对新增代码干净；`service.py` 仍有 5 条 F401/F841 与格式差异，
    经核对为 HEAD 既有，本轮未顺手改动。
  - 未做：`verify_backup` 仍不校验 schema 版本可迁移性；在线库损坏后自动隔离重建会改动用户数据，
    仍需拍板。

### 前端线本轮

- [x] 通道抽屉残留英文表单标签收口 + 新增「表单标签」守卫
  - 收口：`ChannelDrawer.tsx` 的 `label="Channel ID"` → `t("channels.channelId")`、
    `label="Config (JSON)"` → `t("channels.rawConfigLabel")`；`locales/{zh,en}.json`
    同步新增 `channels.channelId`（通道 ID / Channel ID）与 `channels.rawConfigLabel`
    （配置（JSON）/ Config (JSON)）。
  - 守卫：`a11y.guard.test.ts` 新增 `ENGLISH_LABEL_LEDGER`（9 个文件、15 个值，逐条注明理由）
    与用例「form labels are localized or documented technical terms」，扫描 `label=` /
    `aria-label=` 的英文值，断言 found ⊆ documented；凭证/协议专有名词（API Key、Base URL、
    SecretId、AppId、Client ID、CPU、cubic-bezier 等）登记豁免，新值必须走 `t()` 或补台账。
    `ChannelsPanel.test.tsx` 的断言随标签改为 key 回显（`channels.channelId`）。
  - 验证：`npx vitest run src/a11y.guard.test.ts src/pages/Agent/Channels/ChannelsPanel.test.tsx`
    → **21 passed**（守卫 11 + 通道面板 10）；`npx tsc -b` → exit 0；
    `pytest tests/unit/i18n -q` → **96 passed**；`prettier --check` 对两文件的告警均为 HEAD
    既有长行，本轮新增行未被标记。
  - 未做（仍需拍板）：Home 图表 7–10px 微标签统一 12px（Home 目录有修改禁令）；
    `adminUsers.*` 角色/头像键迁中性命名空间（会牵动 6 个消费点）。
  - 下一轮候选（不需拍板）：其余非 Home 目录的英文业务文案（非凭证名）扫描 →
    以及 `resourceVisibility` 残留死键复检。

## 巡检派单（2026-12-03 12:05）：空闲后第六轮

> 巡检结论：上次实质写入停在 12-03 08:21（第五轮台账收尾），两条线空闲约 3.7 小时，
> 按第五轮记录的遗留项派下一轮。后端 18080 实例（PID 23620）仍在跑，未重启、未终止；
> 5399 属 `happyclaw-vue` 另一条线，本轮未触碰。仍保持本地工作区，不提交、不推送、不删除文件。

### 后端线本轮

- [x] T6.4 续：`/api/admin/backup/verify` 增加 schema 版本可迁移性校验（第五轮「未做」项）
  - 改动：`system_archive.py` 新增只读 `check_archive_schema_supported(manifest, dialect)`：
    用 `_max_discovered_version(dialect)` 取本机迁移链上限，仅当 `manifest.schema_version`
    更高时返回中文问题描述；旧版本恢复时会被 `run_migrations` 升级，不报错。
    `service.verify_backup()` 在成员清单检查通过后、且归档 driver 与运行时 dialect 相同
    （跨引擎由恢复路径更早拒绝）时调用它，命中即 `ok=false`。
  - 先测后改：新增 3 条用例（高于上限报「结构版本」、旧版本通过、跨引擎跳过），改前
    首条为红（`assert True is False`），改后转绿。
  - 验证：`pytest tests/unit/api/test_backup_verify.py -q` → **9 passed**；
    `pytest tests/unit/backup tests/unit/api/test_backup_restore_rehydrate.py
    tests/unit/api/test_backup_route_prefixes.py -q` → **67 passed, 1 skipped**；
    `ruff check` 对 `system_archive.py` 与测试文件全绿（`service.py` 的 5 条 F401/F841/UP037
    与格式差异仍为 HEAD 既有，未顺手改动）。
  - 未做：在线库损坏后自动隔离重建会改动用户数据，仍需拍板。

### 前端线本轮

- [x] 非 Home 目录英文业务文案扫描 + `resourceVisibility` 死键复检
  - 扫描口径与结论：`label="…"` 形式 0 处新增；`label: "…"` 对象字面量 88 处经逐条甄别
    全为技术枚举/专有名词（MBTI 字母、WebGPU/WebGL、provider 名、语音人名、协议值、
    PwaDebug 诊断项）；JSX 子节点形式 `<label>English</label>` 共 6 处，其中
    `Transport`、`Command` 属可翻译业务文案，已收口为
    `connectors.customMcp.transportLabel`（传输方式 / Transport）与
    `connectors.customMcp.commandLabel`（启动命令 / Command）。
  - 守卫补口：旧守卫只扫 `label=` 属性，看不到 `<label>` 子节点；`a11y.guard.test.ts`
    新增 `JSX_LABEL_LEDGER` 与用例「JSX form labels are localized or documented
    technical terms」，扫描 `<label>` 可见文本，断言 found ⊆ documented。首跑即抓出
    漏改的 `Command`（红→改→绿），证明守卫有效。
    豁免登记（`CustomMcpServerCard.tsx`）：URL、Client ID、Client Secret、Scope，
    理由为 OAuth/MCP 协议字段名与厂商控制台一致。
  - 死键复检：`resourceVisibility.groupAccess` 在 `dashboard/src` 零引用（真死键）；
    `resourceVisibility.groupAccessHint` 仍被 `StorageBackendModal`、`InstalledPluginsPanel`
    传入 `ResourceVisibilityCollapse`，而该组件 `return null`，实际不会渲染。
    按「禁止删除已有内容」与 AGENTS.md「死代码只提不删」，两者本轮均未删除，仅留痕待拍板。
  - 验证：`npx vitest run src/a11y.guard.test.ts --testTimeout=90000` → **12 passed**
    （原 11 + 新增 1）；`npx tsc -b` → exit 0；`pytest tests/unit/i18n -q` → **96 passed**；
    `prettier` 对两文件的告警经与 `prettier` 期望输出逐行对比，确认剩余差异为 HEAD 既有长行，
    本轮新增行已按其输出改写（1 处 `reason` 换行、1 处 `<label>` 换行）。
  - 下一轮候选（不需拍板）：确认 `ResourceVisibilityCollapse` 的残余调用点是否可安全移除；
    确认后再谈是否清理两个死键。

## 巡检派单（2026-12-03 20:10）：空闲后第七轮

> 巡检结论：上轮台账停在 12-03 12:24，但工作区在 16:08–16:22 还有一批**未记账**改动
> （后端 `chat/serialize.py` 延迟导入；前端 `StorageBackendModal`、`InstalledPluginsPanel`
> 移除 `ResourceVisibilityCollapse` 调用，locales 同步整理）。自 16:22 起两条线无新写入，
> 空闲约 3.8 小时。后端 18080 实例（PID 23620）仍在跑，`/api/health` 200；
> 5173 无监听（前端 dev server 已停），5399 属 `happyclaw-vue` 另一条线，本轮未触碰。
> 本轮只做核销、只读核查与台账登记，未改业务代码，未提交、未推送、未删除文件。

### 后端线本轮（核销 + 收尾判定）

- [x] 核销 16:14 `chat/serialize.py` 延迟导入
  - `pytest tests/unit/api/test_chat_serialize.py -q` → **8 passed**（92.79s）。
  - `import happyclaw.api.routers.chat.serialize` 后 `langchain_core.messages` 仍为 True：
    该链路上游（`api.common.agent_workspace` → harness）已把它拉起，因此本轮改动只是把
    serialize 自己的模块级依赖后移，**不声称启动收益**（与 12-02 同口径）。
- [x] 核销 12-03 01:21 遗留：`workspace.py` 的 `doc_edit`/`docx` 延迟导入
  - `import happyclaw.api.routers.workspace` → `docx_loaded=False`、`doc_edit_loaded=False`。
  - `pytest tests/integration/test_workspace_api.py -q`（basetemp 落 E 盘）→ **27 passed**
    （372.74s）。补上该轮「未跑集成测试」的缺口。
- [x] T6.2 剩余候选（qcc mcp / gateway 链）核查，启动侧可砍导入项已清空
  - `import happyclaw.api.app`（热态同机）3.88s；此时 `mcp`、`mcp.client.streamable_http`、
    `happyclaw.infra.connectors.qcc`、`happyclaw.infra.connectors.service`、`happyclaw_gateway`
    均不在 `sys.modules` —— 连接器服务与 qcc 已是按需导入，12-02 列的
    「qcc 的 mcp 模块级导入」不在启动路径，无可再砍项。
  - 剩余冷启动大头仍是冷读（既有结论），按已定的 PyInstaller onedir 方向处理；
    本轮不再新增导入收窄改动，T6.2 总项保留到打包后配对复测。
- [x] T6.5 隐式全局状态审计（只读，不改代码，已回填到上方 T6.5）
  - `PluginRegistry` 是 harness 包内 `__new__` 类级单例，本仓多处调用均为使用方，按
    AGENTS.md 不在本仓重写。
  - 仓内模块级可变状态抽查为有界进程缓存：`channels.py` 钉钉注册会话有 TTL + 256 上限与
    prune；`terminal.py::_sessions` 有 `_MAX_SESSIONS=10` 硬顶且关闭即删；
    `cloud/tencent.py` 三个缓存均为 TTL 字典；`plugin_channels.py` 五个字典按插件/渠道
    kind 随 apply 重建。
  - 唯一未设上限的是 `api/routers/update_store.py::_tasks` 与
    `ollama_download_store.py::_tasks`（每次人工升级/下载一个条目）。加保留上限会改变
    「旧任务查询」语义，按「无请求不改行为」留下轮拍板。

### 前端线本轮（核销 16:22 改动）

- [x] `StorageBackendModal` / `InstalledPluginsPanel` 移除 `ResourceVisibilityCollapse`
  - 该组件在 `components/ResourceVisibilityFields/index.tsx:98` 里 `return null`，移除调用
    无可见行为变化；单人场景下 `visibility`/`group_ids` 仍按原值提交，编辑旧数据不被改写。
  - `npx tsc -b` → exit 0（`noUnusedLocals`/`noUnusedParameters` 均开启，无孤儿导入）。
  - `npx vitest run src/a11y.guard.test.ts --testTimeout=90000` → **12 passed**（158.96s）。
  - `pytest tests/unit/i18n -q` → **96 passed**；当前 `resourceVisibility` 仅保留
    `label` / `needGroup` / `localOnlyHint`，与代码 18 处引用一一对应，无缺键。
- [x] locales 16:18 整理核对：zh/en 键集合与占位符契约通过（同上 96 passed）。
- 遗留（不改）：`ResourceVisibilityCollapse` 导出已无调用点，属死代码，按约定只提不删。

### 下一轮派单（均需拍板，本轮未执行）

- 前端：Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- 前端：`adminUsers` 剩余 11 条角色/头像键是否迁到中性命名空间（牵动 AvatarPicker 等消费点）。
- 后端：`update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限（会改变旧任务查询语义）。
- 后端：T6.4 在线库损坏后自动隔离重建、T7.2 deepseek-harness 低风险护栏点（此前已标注需拍板）。

## 巡检派单（2026-12-04 00:30）：空闲后续做第八轮

> 巡检结论：上轮台账停在 12-03 20:17（第七轮），自 16:22 起 `src/` 与 `dashboard/` 两条线
> 均无新写入，空闲约 8 小时；18080 后端实例已停（无监听），5173 前端 dev server 未起。
> 两条线都在正常空闲态，没有在途工作被打断。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 本轮续做 T6.6 残余漏口与前端英文可见文案本地化，均为已批准方向，不需拍板。

### 后端线本轮（T6.6 残余漏口收口）

- [x] `infra/cloud/tencent.py`：4 处把原始异常/网关返回体拼进 `CloudError` message 的漏口收口。
  原始信息只进 `logger.warning`，响应体统一中文：
  - `_post_json` HTTPError：`HTTP {code}: {detail}` → “腾讯云 OAuth 网关返回错误（HTTP {code}）”
  - `_post_json` 通用传输异常：`{exc}` → “腾讯云 OAuth 网关不可达，请检查网络后重试”
  - `_post_json` Error 字段：`json.dumps(parsed["Error"])` → “腾讯云 OAuth 网关返回错误，请稍后重试”
  - `credential_from_tccli` 读失败：`{exc}` → “tccli 凭证无法读取，请重新授权”
- [x] `api/routers/cloud.py`：`refresh` 路由外 1 处 `f"本机凭证已失效: {exc}"` → 固定中文
  “本机凭证已失效，请重新授权。”，异常进 `logger.warning`。
- [x] `api/routers/providers.py`：codex device oauth 轮询失败写 pending 的 `error: str(exc)` →
  固定中文 “登录失败，请重新开始”，异常仍走 `logger.exception`。
- [x] `api/routers/connectors/instances.py`：5 处 `str(exc)` 用户可见字段收口：
  - 自定义 MCP patch/delete、解除 QCC 授权的 `ValueError`：`HappyClawError` message 改中文，异常进 `logger.warning`；
  - `/connectors/{id}/test` 与 `/connectors/test-credentials` probe 失败：返回 “连接器测试失败，请检查网络或凭据后重试。”，异常进 `logger.exception`。
- [x] 全树复核：`api/routers` 下 `detail=f"...{exc}"` 模式 = 0；
  剩余 18 处 `str(exc)` 经核对全部为受控领域错误（cloud.py 的 9 处捕获已中文化的 `CloudError`；
  memory_storage 的 5 处捕获 `tr(...)` 已中文化的 `ValueError`；ollama/onnx/chat/update 在前序轮次已核对），
  无需改动。T6.6 全量收口至此完成。

### 前端线本轮（英文可见文案本地化）

- [x] `pages/Setup/index.tsx`：硬编码 “Checking setup status…” → `t("wizard.checkingStatus")`，
  `locales/en.json` + `locales/zh.json` 同步新增该键。
- [x] `pages/Agent/Connectors/index.tsx`：授权占位弹窗 `document.title` “Feishu Auth” → “HappyClaw”，
  正文 “Loading…” → `t("common.loading")`。

### 验证

- `ruff check` + `ruff format --check` 对 4 个后端文件 → 全绿。
- `pytest tests/unit/i18n -q` → 96 passed（含键集合/占位符契约，覆盖本轮新增 locale 键）。
- `npx tsc -b` → exit 0（前端改动无类型错误）。
- `pytest tests/unit/connectors tests/unit/infra/cloud -q` → 335 passed, 1 skipped；3 个 `test_agently_auth.py`
  失败，单独复跑 `pytest tests/unit/connectors/test_agently_auth.py -q` → 7 passed 全绿。
  判定为全量并发下 E 盘高负载导致的子进程解析时序偶发（失败测试只 import `infra.connectors.gateway.agently_auth`，
  与本轮改动的 4 个文件无交集），非本轮引入，记录为既有 flaky。

### 下一轮派单（均需拍板，本轮未执行，继承第七轮不变）

- 前端：Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- 前端：`adminUsers` 剩余 11 条角色/头像键是否迁到中性命名空间（牵动 AvatarPicker 等消费点）。
- 后端：`update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限（会改变旧任务查询语义）。
- 后端：T6.4 在线库损坏后自动隔离重建、T7.2 deepseek-harness 低风险护栏点（此前已标注需拍板）。

## 巡检派单（2026-12-04 04:10）：空闲后第九轮（核验轮）

> 巡检结论：上轮台账与工作区实质写入停在 12-04 01:09，两条线均空闲约 3 小时；巡检时无
> pytest / tsc / vitest 在途进程，18080 与 5173 均无监听（后端实例与前端 dev server 均已停）。
> 台账遗留派单项 4 条全部需拍板，故本轮不改业务代码，只做工作区健康核验与 T0.2 基线补跑。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 双线核验结果

- 前端类型：`npx tsc -b` → exit 0。
- 前端守卫：`npx vitest run src/a11y.guard.test.ts --testTimeout=90000` → **12 passed**
  （单文件 906s，其中 setup 589s；本轮曾出现两个 `tsc -b` 并发互抢 `.tsbuildinfo`，
  已终止重复进程，后续不再并发起同类构建）。
- i18n 契约：`pytest tests/unit/i18n -q` → **96 passed**（zh/en 键集合与占位符一致）。
- 后端静态检查：变更的 53 个 py 文件 `ruff check` 命中 11 条，经 `git diff` 逐条核对
  **全部落在 HEAD 既有行**（`agent_tools.py` I001、`chat/serialize.py` I001、
  `update.py` F401/UP037 邻近行、`backup/service.py` F401×3/F841/UP037、`selfcheck.py` UP037×2），
  无一条由本线未提交改动引入；按 AGENTS.md「不顺手改无关代码」保持不动。
  全仓 `ruff check src tests` → 265 条；`ruff format --check` → 252 个文件级差异（240 would reformat），
  属仓库级既有债务，不在本轮范围。
- T0.2 全量单测基线：**本轮未取得**。串行 `pytest tests/unit -q` 05:28 起连续运行 2 小时 42 分
  （至 08:10）仍在 `tests/unit/agents` 段推进（basetemp 目录已增到 460+，非挂死，属 E 盘冷读下的
  正常慢速），为控制巡检时长主动终止；`--collect-only` 单独跑 3 分钟亦未完成收集。
  结论：本机不适合把「全量单测串行」当基线，T0.2 继续开放；下一轮改为按目录拆分、
  用已装好的 `pytest-xdist 3.8.0`（`-n 4 --dist loadfile`）分段补基线，避免单次长跑被回收。

### 下一轮派单（仍需拍板，继承第七/八轮不变）

- 前端：Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- 前端：`adminUsers` 剩余 11 条角色/头像键是否迁到中性命名空间（牵动 AvatarPicker 等消费点）。
- 后端：`update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限（会改变旧任务查询语义）。
- 后端：T6.4 在线库损坏后自动隔离重建、T7.2 deepseek-harness 低风险护栏点（此前已标注需拍板）。

## 巡检派单（2026-12-04 12:02）：空闲后第十轮（T0.2 基线 + 测试漂移收口）

> 巡检结论：上轮台账停在 12-04 08:12（第九轮收尾），工作区实质写入停在 04:37 的测试缓存，
> 两条线空闲约 4 小时。巡检时无在途 pytest / tsc / vitest；18080、5173、5399 全部无监听
> （后端实例与前端 dev server 均已停）。
> 盘点 12-04 工作区：09:10 会话遗留的后台任务已产出 `.perf/t02-baseline-xdist.log`，本轮据此
> 补全 T0.2。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮（T0.2 基线落定）

- [x] T0.2 全量单测基线取得（xdist 分段执行）
  - 命令：`pytest tests/unit -n 4 --dist loadfile`，日志 `E:\HAPPYclaw\.perf\t02-baseline-xdist.log`
    → **60 failed / 5368 passed / 201 skipped，9133.72s（2:32:13）**。
  - 归因办法：把 14 个可疑文件**串行**复跑（`t02-verify-serial.log`）→ **13 failed / 452 passed /
    39 skipped，5406.82s**。两者之差即并行噪声。
  - 并行独有（串行转绿，不计入代码问题）：`infra/setup/test_self_update.py` 24 条全部转绿——
    该文件每个用例都起 python 子进程探测目标目录版本，4 个 worker 并发时在 E 盘冷读上集体超时；
    CLI 9 条（多个用例共用 `.perf/home-t02`，xdist 并发下首个用例建好后其余撞
    「already exists and is not empty」）；`test_docker_entrypoint` 5 条（msys bash 超时）；
    `agently_auth/watch` 4 条（既有 flaky）；`import_lightweight` 1 条（超时）。
  - 结论：本机全量基线可用，但**不能直接采信并行结果**；含子进程/bash 的目录须串行或单 worker。

### 后端线本轮（基线暴露的真实缺陷，均已修并复验）

- [x] 迁移链 v31 崩溃（真实缺陷，非环境）
  - 现象：`tests/unit/test_user_locale.py::test_legacy_users_table_gets_locale_column` 报
    `sqlite3.OperationalError: no such table: cron_runs`，串行同样复现。
  - 根因：`migrate/cron.py::_ensure_cron_run_schema` 在 `cron_jobs` 表缺失时**提前返回**
    （不创建 `cron_runs`），而 `migrate/steps.py` 的 v31 分支无条件执行
    `_ensure_column(db, "cron_runs", "note", "TEXT")` → 任何「水位在 30 以下、物理库又缺
    cron_jobs」的库（旧备份恢复、降级库）升级到 31 直接中断整条迁移链。
  - 修复：v31 加 `if _table_exists(db, "cron_runs"):` 守卫，与 v30 的提前返回保持同一套幂等语义。
  - 验证：`pytest tests/unit/test_user_locale.py` → **6 passed**；
    `pytest tests/unit/backend/test_resolver.py tests/unit/db tests/unit/test_user_locale.py`
    → **222 passed, 3 skipped**（897.94s）。
- [x] `scripts/release_download_links.py` 默认仓库仍是上游
  - `GITHUB_REPO` 默认值 `TencentCloud/Octop` → `xkx121029/HappyClaw`（本地直跑生成发布说明时
    链接指向本仓；CI 仍由 `GITHUB_REPOSITORY` 覆盖，fork 行为不变）。
  - 验证：`pytest tests/unit/test_release_download_links.py -q` → **5 passed**；ruff check 全绿。
    `ruff format --check` 的差异在 `main()` 既有长行（HEAD 既有），未顺手改动。
- [x] `browser_media` 改名后测试未跟上（2 条）
  - 源码已把 `octop_browser_profiles_dir` 改为 `happyclaw_browser_profiles_dir`，测试仍 import 旧名，
    报 `ImportError` / `AttributeError`。
  - 修复：`tests/unit/browser/test_browser_setup.py` 两处改用新名（调用与断言内容不变）。
  - 验证：`pytest tests/unit/browser/test_browser_setup.py -q` → **12 passed, 6 skipped**。
- [x] 插件 UI meta 契约漂移（1 条）
  - 源码 `parse_plugin_ui_meta` 已返回 `{entry, manifest, surfaces, pages, nav, invoke}`
    （docstring 明示 v1.1 侧栏契约），测试仍只断言前三键。
  - 修复：`tests/unit/test_plugin_manager.py` 期望补齐 `pages: []`、`nav: None`、
    `invoke: {"tools": [], "timeout_seconds": 120.0}`（`parse` 与 `list_installed` 两处）。
  - 验证：`pytest tests/unit/test_plugin_manager.py -q` → **21 passed**。
- [x] resolver 测试依赖临时目录所在盘符（1 条）
  - `test_windows_neutralize_same_drive_root_kept` 拿 `tmp_path` 当 workspace，断言 `C:/` 原样保留；
    本机 `--basetemp` 在 E 盘 → 判为异盘被改写，必红（CI 上 TEMP 在 C: 才碰巧通过）。
  - 修复：改为显式 `Path("C:/Users/me/.happyclaw/agents/AGT001")`，与用例语义（同盘保留）一致。

### 仍红（本轮未改，需拍板或属环境）

- fnos 品牌残留 4 条：`fnos/native/cmd/main` 仍是 `octop-native` 路径、`octop.pid`、
  `octop-start-error.txt`、`free_octop_ports`，wizard JSON 仍写「Octop 数据目录」。
  测试与 `fnos/docker` 侧均已期望 happyclaw 命名。改动会牵动**已部署飞牛原生包**的
  目录/进程名迁移（同桌面端 `~/.octop` → `~/.happyclaw` 自动迁移），需先定迁移策略。
- `infra/dsh/test_llm_routing.py::test_version_mismatch_warns_and_is_reported`：
  实际 harness 1.0.14 与 `REQUIRED_HARNESS_VERSION` 1.0.9 不一致 → 告警非空。
  需决定是否先跑 LLM parity fixtures 再提升已验证版本号。
- `agents/test_agent_registry.py::test_boot_start_timeout_marks_failed_and_continues`、
  `agents/test_agent_manager.py::test_reload_agent_does_not_block_event_loop`：串行下仍
  `TimeoutError`，E 盘慢导致的时序超时，需单独隔离复跑再定性。
- `mobile/test_docker_install.py::test_probe_tencent_mirror_unreachable`：镜像探测受网络环境影响。

### 前端线

- 无可自主执行项（第七/八轮已核销），本轮未触碰 `dashboard/`；两条拍板项不变。

### 下一轮派单（均需拍板，本轮未执行）

- 后端：fnos/native 品牌改名 + 已部署包升级迁移策略（新增，优先级最高）。
- 后端：harness 版本守卫与 parity fixtures（新增）。
- 前端：Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- 前端：`adminUsers` 剩余 11 条角色/头像键是否迁到中性命名空间（牵动 AvatarPicker 等消费点）。
- 后端：`update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限（会改变旧任务查询语义）。
- 后端：T6.4 在线库损坏后自动隔离重建、T7.2 deepseek-harness 低风险护栏点。

## 巡检派单（2026-12-05 00:50）：空闲后第十一轮（仅一条可自主节点）

> 巡检结论：两条线均空闲。最后一次代码写入为前端 12-04 20:56（`dashboard/src/locales`）、
> 后端 12-04 16:11（`src/happyclaw/__init__.py`）；12-04 21:05 的 `tests/unit/db` 改动属第九轮验证收尾。
> 巡检时无 pytest / tsc / vitest 在跑；18080 实例 idle（`/api/runtime/activity`
> `busy=false, running_agents=0, active_turns=0`）。仍保持本地工作区，不提交、不推送、不删除文件。

### 校验上一轮收尾状态（本轮先做，不改代码）

- 前端：`dashboard` 下 `npx tsc -b` → 退出码 0；`pytest tests/unit/i18n -q` → 96 passed。
  AvatarPicker 的 11 个 `adminUsers.avatarIcon*` 键已迁到 `avatarPicker.iconLabels.*`；
  `adminUsers` 命名空间在 zh/en 两包内保留，仍有 10 处在用键
  （`seedRole*`、`roleDescriptionEmpty`、`avatarSamples`、`avatarDefault`、`loadFailed`），无悬空 key。
- 后端：18080 实例 `/api/health`、`/api/runtime/activity` 均 200。

### 后端本轮（T6.2 延续：把 ACME 栈挪出 deferred 批）

- 基线（`.perf/importtime-deferred-20261205.txt`，冷进程导入 deferred 批）：`api.routers.tls` 累计 18.4s，
  其中 `acme_issue` 12.0s、`acme` 3.1s、`josepy` 2.9s、`OpenSSL` 4.8s（父子有重叠）。
- 改动：`infra/setup/tls/manager.py` 的 `issue_certificate_http01` / `preflight` 改为函数内惰性导入，
  用 `_issue_certificate` / `_preflight` 两个包装放进 `asyncio.to_thread`，避免在事件循环线程里做冷读；
  `api/routers/tls.py` 的 `PreflightResult` 收到 `TYPE_CHECKING`。路由路径、返回契约、状态机不变。
- 复测（`.perf/importtime-deferred-20261205-after.txt`）：`api.routers.tls` 累计 18.4s → 0.25s；
  `acme` / `josepy` / `OpenSSL` / `acme_issue` / `preflight` 不再出现在 deferred 批。
  同窗口 warm 配对（强制先导入 acme_issue vs 当前代码）两轮：24.7/23.2 vs 25.1/23.0，
  warm 下差值落在 ±2s 噪声内，收益只体现在冷盘首包（warm 下 acme 栈自身仍约 1.7s CPU）。
- 验证：`pytest tests/unit/infra/setup/tls -q` → 32 passed；ruff check/format 两文件全绿；
  隔离实例（`.perf/home-tls-1205`，127.0.0.1:18090）health 8s 200、`/api/admin/tls/status`
  deferred 挂载后 28s 200，返回 `tls/task/eligible` 结构正常。
- 剩余大头：`agent_files` 15.1s、`api.common.workspace` 14.8s（含 deepagents）、
  `api.routers.channels` 9.1s（gateway 链）、`backup` 5.3s（含 teams/room 5.1s）。
  其中 deepagents 已在 critical 批支付；channels / backup 是否继续后移需权衡面板可用时间，留给下一轮拍板。

### 前端线

- 无我方可自主执行项（两条拍板项未变）；本轮仅做校验，未改 `dashboard/`。

### 待拍板（沿用第十轮，新增一条时间口径确认）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间（牵动 5 个消费文件）。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建。
- 任务说明中的截止时间「2026-11-12 19:30」早于当前日期，本轮按「继续巡检」执行，需确认该口径是否仍有效。

## 巡检派单（2026-12-05 04:05）：空闲后第十二轮

> 巡检结论：第十一轮实质写入停在 12-05 00:26–00:43（ACME 延迟导入 + 台账），后端线空闲约 3.3 小时；
> 前端线最后写入为 12-04 20:56（`dashboard/src/locales`），空闲约 7 小时。巡检时无 pytest / tsc / vitest
> 在途；18080 实例仍在跑（12-04 19:47 启动），`/api/health` 200，`/api/runtime/activity` 为
> `busy=false, running_agents=0, active_turns=0`。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮（仍红项定性与隔离）

- [x] `test_boot_start_timeout_marks_failed_and_continues` 单独隔离复跑仍红，但 traceback 定位到
  非被测行为：Fake harness 的 `seed_default_subagent()` 与 `_post_start_agent` 的
  `sync_happyclaw_builtin_skills()` 都在真实写盘（deepagents `to_thread` 上传，落在 E 盘），
  2s 外层断言被这部分 I/O 吃掉；日志已出现 `Agent slow1 start timed out … continuing boot`，
  ok1 随后正常进入启动，**不是 boot 死锁**。
- 改动（只动测试，不改产品代码）：在该用例内把 `FakeHarnessAgent.seed_default_subagent` 与
  `happyclaw.infra.agents.builtin_skills.sync_happyclaw_builtin_skills` 换成 AsyncMock，
  保留 2s 断言与 `slow1=failed / ok1=running` 全部校验。
- 验证：两条用例同跑 → **2 passed, 11.93s**（改前 1 failed / 1 passed, 46.74s）；另一条
  `test_reload_agent_does_not_block_event_loop` 隔离下本就通过。原「仍红」清单少一条。

### 前端线本轮（时间文本统一服务器时区）

- 依据 AGENTS.md「用户可见时间必须传服务器 timeZone」，收口 4 处裸 `toLocale*`：
  `pages/Control/DeviceLink/index.tsx`（事件时间/心跳）、
  `pages/Control/RemoteDesktop/ConnectorPairingPanel.tsx`（配对请求时间）、
  `pages/Mobile/MobileControl/index.tsx`（配对/设备时间）、
  `pages/Agent/Channels/components/ChannelCard.tsx`（最近入站时间）。
  统一用 `useServerTimezone()` 注入 `timeZone`，展示粒度与原来一致（只补时区，不改格式）。
- 验证：`npx tsc -b` → exit 0；`npx vitest run src/pages/Agent/Channels/ChannelsPanel.test.tsx
  --testTimeout=90000` → **10 passed**；`prettier --check` 三个文件的告警经与 HEAD 版本对比，
  确认全部是既有格式债务，本轮新增行符合 prettier 输出。
- 下一轮可自主候选：CloudHosts 明细面板（`NodeDetailView.tsx` 等约 152 处中文直写，
  英文界面会看到中文）与其余 Control 老页面文案本地化，本轮未展开。

### 待拍板（沿用上一轮，不变）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

## 巡检派单（2026-12-05 08:05）：空闲后第十三轮

> 巡检结论：第十二轮实质写入停在 12-05 04:07–04:17（前端时区收口 + 后端测试隔离），
> 到本轮巡检时两条线均空闲约 3.8 小时；无 pytest / tsc / vitest 在途；
> 18080 实例仍在跑（12-04 19:47 启动），`/api/health` 200，
> `/api/runtime/activity` 为 `busy=false, running_agents=0, active_turns=0`。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 前端线本轮（CloudHosts 明细面板本地化）

- [x] `pages/Control/CloudHosts/components/NodeDetailView.tsx` 中文直写收口
  - 新增 `cloud.detail.*` 132 个键（zh/en 同键同占位符），覆盖区间标签、指标名、
    状态文案、KPI 卡、趋势图空态/稀疏提示、悬浮气泡、观察项、详情行、底部三块与页脚。
  - 数据型中文保留：地域代码 → 中/英城市名改为本地双语映射（`CITY_NAME[region].{zh,en}`），
    不塞进文案包；代码注释不动。
  - 顺带按 AGENTS.md 时间规则收口：`clock` / `dateTime` 改走 `useServerTimezone()`，
    `Intl.DateTimeFormat` 显式传 `timeZone`；`buildAxisTicks` 改为接收格式化函数，
    轴刻度与 `MM/DD` 同步使用服务器时区（原先裸 `toLocaleTimeString("zh-CN")`）。
- [x] `pages/Control/CloudHosts/index.tsx` 残量收口
  - 侧栏健康标签、凭据倒计时（秒/分钟/小时）、`未命名`、规格列改走 `cloud.detail.*`；
    已有键的 `t(key, "中文兜底")` 保持原样（键存在时兜底不渲染）。
- 验证：`npx tsc -b` 退出码 0；`npx prettier --check` 对两个 tsx 与两包 locale 全绿；
  `pytest tests/unit/i18n -q` → **96 passed**（键集一致、占位符一致、无悬空引用）。
- 剩余：`CloudAiPanel` / `CloudOverviewBoard` / `MetricTrendChart` 等 Control 老页面仍有中文直写，
  下一轮可继续按同一方式收口；两条拍板项未变（Home 微标签、adminUsers 残键）。

### 后端线本轮（AgentManager 的 MCP 转发面拆成 mixin）

- [x] 新增 `infra/agents/agent_mcp.py::AgentMcpMixin`，把 `manager.py` 中 13 个
  MCP/连接器转发方法原样搬出：`reload_connectors*`、`invalidate_mcp_tool_cache`、
  `mcp_server_labels_for_user`、`resolve_tool_display_name_for_chat`、`_server_lock`、
  `_get_or_load_mcp_tools`、`merge_turn_mcp_servers`、`present_mcp_names_for_viewer`、
  `align_mcp_names_to_harness`、`mcp_names_for_chips`、`default_mcp_servers`、
  `default_knowledge_base_ids`、`prepare_chat_mcp`、`_attach_gateway_tools`。
  `manager.py` 61646 → 56646 字节（1291 行），公开方法与调用点未变；
  `manager_base.py` 补 `_mcp()` 桩，`AgentManager` 基类列表加入 `AgentMcpMixin`。
- 验证：`pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_mcp_tool_cache.py
  tests/unit/agents/test_agent_registry.py -q` → **223 passed, 1 skipped**（368s）；
  导入冒烟 `issubclass(AgentManager, AgentMcpMixin)` 与两个转发方法均可达。
  ruff 0.15.20 对三个改动文件：本轮新增行无告警；`manager.py` 的 3 条 I001 与 2 处
  format 差异用 `git show HEAD:… | ruff …` 复现，属既有格式债（勿顺手改）。
- 剩余可拆候选：`stream` / `call` / HITL 分发段、`_start_agent` 启动段、
  子代理摘要与 peer 元数据段；均属纯搬移，需保持 `AgentManager` 公开方法签名不变。

### 待拍板（沿用上一轮，不变）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

## 巡检派单（2026-12-05 12:10）：空闲后第十四轮

> 巡检结论：第十三轮实质写入停在 12-05 08:16–08:21（前端 CloudHosts 明细面板 + 后端 MCP mixin），
> 到本轮巡检时两条线均空闲约 4 小时；巡检时无 pytest / tsc / vitest 在途；
> 18080 实例仍在跑（12-04 19:47 启动），`/api/health` 200，
> `/api/runtime/activity` 为 `busy=false, running_agents=0, active_turns=0, running_jobs=0`。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 前端线本轮（CloudAiPanel 文案本地化）

- [x] `pages/Control/CloudHosts/components/CloudAiPanel.tsx` 中文直写收口
  - 新增 `cloud.aiPanel.*` 54 个键（zh/en 同键同占位符）：面板标题、新建/历史入口、
    空历史与未命名会话、专家未就绪与会话加载失败、实例关联卡、载入与空态提示、
    运行计时（≥20s 长文案与普通文案）、工具折叠条与失败前缀、秒/分秒时长、
    7 个实例状态标签、输入框三种 placeholder、等待审批提示、发送/停止/取消本轮。
  - 快捷气泡改为 `buildQuickAsks(t)`：4 组 label + prompt 全部走文案键（英文界面下
    发给模型的运维指令同步为英文）；`stateLabel` / `threadLabel` / `formatElapsed` /
    `toolStepLabel` / `toolStepPreview` 改为显式接收 `TFunction`，组件内统一取 `t`。
  - 保留不改：用户消息里的 `[当前云服务器]` 上下文头与 `名称` / `实例ID` / `地域` /
    `状态` / `规格` 解析字面量（模型侧数据协议 + 旧消息兼容），代码注释不动。
- 验证：`npx tsc -b` 退出码 0；`npx prettier --check` 对本文件与 zh/en 两包全绿
  （文件内 `\r\n` 统一为 `\n`，与上一轮 NodeDetailView 处理方式一致）；
  `pytest tests/unit/i18n -q` → **96 passed**；
  `npx vitest run src/a11y.guard.test.ts` → **13 passed**（174s，静态 a11y 守卫）。
- 剩余：`CloudOverviewBoard.tsx`（约 72 行中文）与 `MetricTrendChart` 等 Control 老页面
  仍可继续同法收口；两条拍板项未变（Home 微标签、adminUsers 残键）。

### 后端线本轮（AgentManager 的子代理/peer 面拆成 mixin）

- [x] 新增 `infra/agents/peer.py::AgentPeerMixin`，把 `manager.py` 中 4 个方法原样搬出：
  `list_subagent_summaries`、`_refresh_peer_entry`、`_apply_peer_profile_metadata`、
  `_peer_manifest_metadata`，并把模块级 `_fill_missing_subagent_colors` 一并迁入。
  `manager.py` 56646 → 52720 字节（1291 → 1197 行），`peer.py` 113 行；
  同时移除搬移后不再使用的 `json` / `pathlib.Path` / `AgentEntry` 导入；
  `manager_base.py` 补 `_apply_peer_profile_metadata` 桩，基类列表加入 `AgentPeerMixin`。
  公开方法与 `bind_peer_enrich(self._refresh_peer_entry)` 调用点不变。
- 验证：`pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py
  tests/unit/agents/test_mcp_tool_cache.py -q` → **223 passed, 1 skipped**（563.63s）；
  导入冒烟 `issubclass(AgentManager, AgentPeerMixin)` 成立、MRO 位置 14、
  `list_subagent_summaries` 签名不变。ruff check 仅剩 manager.py 的 3 条 I001，
  用 `git show HEAD:… | ruff check --stdin-filename … -` 复现同为 3 条，属既有格式债；
  `peer.py` / `manager_base.py` check 与 format 全绿。
- 剩余可拆候选：`stream` / `call` / HITL 分发段、`_start_agent` 启动段；
  均属纯搬移，需保持 `AgentManager` 公开方法签名不变。

### 待拍板（沿用上一轮，不变）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

## 巡检派单（2026-12-05 16:20）：空闲后第十五轮

> 巡检结论：第十四轮实质写入停在 12-05 12:06–12:25（前端 CloudAiPanel + 后端 peer mixin 与台账），
> 本轮巡检时两条线均空闲约 4 小时；巡检时无 pytest / tsc / vitest 在途；
> 18080 实例仍在跑（12-04 19:47 启动），`/api/health` 200，
> `/api/runtime/activity` 为 `busy=false, running_agents=0, active_turns=0, running_jobs=0`。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 前端线本轮（CloudOverviewBoard 文案本地化）

- [x] `pages/Control/CloudHosts/components/CloudOverviewBoard.tsx` 中文直写收口
  - 新增 `cloud.overview.*` 59 个键（zh/en 同键同占位符），分 10 个子块：
    `reason`（8 种关注原因）、`band`（稳态横幅/关注计数/采样时间）、`kpi`（四张卡的正负脚注）、
    `matrix`（矩阵标题、图例、悬浮标题、两条脚注）、`region`（在线比与关注后缀）、
    `trend`（趋势标题/加载/抽样/空态）、`distribution`、`attention`（表头与空态）、
    `events`（事件标题/徽标/空态/单行摘要）、`footer`（汇总/覆盖/来源）。
  - 健康档与 CPU/内存标签复用既有 `cloud.detail.status*` / `metricCpu` / `metricMem`，
    不重复造键；`HEALTH_LABEL` 改为键表，`reasonOf` 改为接收 `TFunction`。
  - 按 AGENTS.md 时间规则收口两处裸 `toLocaleTimeString("zh-CN")`：横幅采样时间与事件时间
    统一走 `useServerTimezone()` + `formatServerHourMinute`，展示粒度仍为 `HH:mm`。
  - 保留不改：数据协议字段、`"—"` 占位符、`<40%` 等区间阈值、代码注释。
- 验证：`npx tsc -b` 退出码 0；`npx prettier --check` 对本文件与 zh/en 两包全绿；
  `pytest tests/unit/i18n -q` → **96 passed**；
  `npx vitest run src/a11y.guard.test.ts` → **13 passed**。
- 剩余：同目录 `CloudOverviewBoard` 已清零，但 `NodeDetailDrawer`（约 240 处）、
  `MetricHeatmap`（109）、`NodeOverview`（97）、`ClusterDashboard`（74）、`NodeDashboard`（33）
  仍有中文直写，下一轮可继续按同一方式收口（先确认这些组件是否仍在路由中被使用）。

### 后端线本轮（AgentManager 的档位分发面拆成 mixin）

- [x] 新增 `infra/agents/dispatch.py::AgentDispatchMixin`，把 `manager.py` 中
  `stream` / `call` / `resume_hitl` / `cancel_stream` 与 `_thread_execution_lock` 原样搬出；
  `manager.py` 52720 → 48016 字节（1060 → 967 行），`dispatch.py` 110 行。
  `manager_base.py` 补 `_require_live_agent` / `_track_invocation`（`AbstractAsyncContextManager`）/
  `_dispatch_agent_id` / `_apply_pending_bootstrap_graph_refresh` / `_prepare_stream_request` /
  `_stream_model_label` / `_finalize_session_workspace` / `thread_workspace_path` 桩，
  并声明 `_thread_execution_locks` 属性；基类列表加入 `AgentDispatchMixin`。
  同时移除搬移后不再使用的 `cast` / `hitl_thread_scope` / `thread_id_from_request` /
  `turn_model_scope` / `_norm_path` 导入。公开方法签名与调用点不变。
- 验证：导入冒烟 `issubclass(AgentManager, AgentDispatchMixin)` 成立、MRO 位置 14，
  `stream` / `resume_hitl` / `cancel_stream` 签名与改前一致；
  `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py
  tests/unit/agents/test_mcp_tool_cache.py tests/unit/agents/test_workspace_pool.py -q`
  → **228 passed, 1 skipped**（851.11s）；`dispatch.py` / `manager_base.py` 的 ruff check
  与 format 全绿；`manager.py` 仍只剩 HEAD 既有的 3 条 I001 与 2 处 format 差异（已复现）。
- 剩余可拆候选：`_start_agent` 启动段、`_prepare_stream_request` / `_stream_model_label`
  准备段、`_agent_runtime_bundle`；均属纯搬移，需保持公开签名不变。

### 待拍板（沿用上一轮，不变）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

## 巡检派单（2026-12-05 20:10）：第十六轮（前端在跑，仅后端动工）

> 巡检结论：**前端线正在运行中**——19:02–19:12 落地「圆角档位」功能（`styles/radiusScaleStorage.ts`
> + 测试、`AppearanceLab`、`ThemeContext`、`antd` token、`index.html` 首屏应用），20:00–20:01 用
> `dashboard/scripts/codemod-radius-factor.cjs` 把约 120 个 `.less` 的硬编码圆角改写为
> `calc(Npx * var(--fn-radius-factor))`（备份在 `dashboard/.radius-backup/`，1658 个文件），
> 20:02 跑完 `tsc -b`，20:06 还在改 `knowledgeIcons.tsx` / `PluginIconView.tsx`，20:07 仍在改
> codemod 脚本；dev server 自 19:22 起跑在 5188。按约定**不派活、不打断、不碰 dashboard/**。
> 后端线最后写入为 16:27（第十五轮台账），空闲约 3.5 小时，本轮只做后端。
> 18080 实例已不在运行（`/api/health` 连接被拒），未擅自拉起（HOME 与前端 dev server 的代理目标
> 需先确认）。仍不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮（流式请求准备段 + 运行时 bundle 归位）

- [x] `_prepare_stream_request` / `_apply_dsh_skill_delta` / `_stream_model_label` 原样搬入
  `infra/agents/dispatch.py::AgentDispatchMixin`（三者只被 `stream` / `call` / `resume_hitl` 调用）；
  `dispatch.py` 110 → 185 行，新增 `suppress`、`apply_agent_runtime_to_stream_request`、
  `dsh_skills_prompts_enabled` 导入。
- [x] `_agent_runtime_bundle` 原样搬入 `infra/agents/lifecycle.py::AgentLifecycleMixin`
  （调用方为 lifecycle / reload / memory_maintenance 三个 mixin，经 MRO 解析）；
  `lifecycle.py` 增加约 37 行。
- [x] `manager.py` 移除上述 4 个方法（约 105 行），`_connector_uid_for` 留在原处，
  分区注释改为「connector identity helpers」；清掉搬移后不再使用的
  `apply_agent_runtime_to_stream_request` 与 `dsh_skills_prompts_enabled` 导入。
  `manager_base.py` 桩保持不变（`_prepare_stream_request` / `_stream_model_label` /
  `_agent_runtime_bundle` 仍需跨 mixin 解析）。公开签名与调用点不变。
- 验证（已完成）：导入冒烟 `AgentManager` MRO 中 `AgentDispatchMixin` 位置 14、
  `AgentLifecycleMixin` 位置 2；`_prepare_stream_request` / `_stream_model_label` 归属
  `AgentDispatchMixin`，`_agent_runtime_bundle` 归属 `AgentLifecycleMixin`；
  `stream` 与 `_prepare_stream_request` 签名与改前一致。
  ruff：`dispatch.py` / `lifecycle.py` check + format 全绿；`manager.py` 仍只有 HEAD 既有的
  3 条 I001（126/474/973 行）与 2 处 format 差异（`tools_disabled_set`、`_apply_team_host_config`），
  均与本次改动无关。
- **未完成**：`pytest tests/unit/agents/{test_agent_manager,test_agent_registry,test_mcp_tool_cache,
  test_workspace_pool}.py -q` 在 setup 阶段报 `sqlite3.OperationalError: database or disk is full`
  （5 个 peer manifest 用例 ERROR，退出码 2）；随后 Shell 工具本身开始返回
  `PersistenceFailed: failed to persist execution`，判断为 C 盘空间耗尽，非代码回归。
  待磁盘腾出后重跑该组用例即可闭环。

### 待拍板（沿用上一轮，新增一条环境项）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。
- **C 盘空间耗尽**：pytest 临时 SQLite 与命令输出落盘都失败；可清理范围（系统临时目录、
  `.pytest_cache`、`.tmp-pytest`、`dashboard/.radius-backup`）需授权后才能动手，本轮未删除任何文件。


## 巡检派单（2026-12-06 00:30）：第十七轮（前端刚跑完 typecheck，仅后端动工）

> 巡检结论：**前端线仍在推进，未派活**——最后一批落盘在 12-05 23:50–00:00
> （`GlassLens/settings.ts` 新增背景场景档 `plain/aurora/ocean/sunset/grove`、
> `GlassSettingsPanel` 面板项与模块样式、`styles/glass.css`、`mobile/mobile.css` 收口、
> locales zh/en），00:00–00:04 跑完 `tsc -b`（`node_modules/.tmp/*.tsbuildinfo`
> 时间戳 00:04:33 / 00:04:37），巡检时无 tsc / vitest 在途，距最后落盘约 25 分钟，
> 按约定不碰 `dashboard/`。
> 后端线最后落盘 12-05 20:04–20:15（第十六轮 mixin 搬移 + 台账），空闲约 4 小时，本轮只做后端。
> 环境：C: 13.3GB、E: 141.5GB 可用，第十六轮因写满未跑完的用例已可复跑；
> 18080 实例仍在跑（12-05 20:54 启动）。仍不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮（第十六轮遗留验证 + T6.2 psycopg 惰性收敛收尾）

- [x] 补跑第十六轮遗留用例：`pytest tests/unit/agents -q` → **893 passed, 5 skipped**
  （854.78s）。上次报 `database or disk is full` 的 5 个 peer manifest 用例全部通过，
  第十六轮的 `dispatch.py` / `lifecycle.py` 搬移无回归，该项闭环。
- [x] T6.2 收尾：`psycopg` 惰性化此前只落到 `repos/sso.py` / `repos/user_roles.py`，
  仍有 3 处模块级 try-import（venv 已装 psycopg 时实付约 0.6–0.8s）：
  `infra/users/manager.py`、`infra/auth/ldap/service.py`、`infra/skills/skill_package_store.py`。
  三处各自维护 `_is_unique_violation` / 内联判断，统一改为复用
  `infra/db/repos/_base.py::is_pg_unique_violation`，删除本地副本及随之无用的
  `import sqlite3` 与模块级 psycopg try-import；
  `skill_package_store.is_skill_package_name_conflict` 改为「先判唯一冲突、再查消息含
  `skill_packages`+`name`」，对两种方言的判定结果与改前一致。
- 验证（同机 3 次均值，独立进程 `python -c "import <mod>"`；测试机 venv 已装 psycopg）：
  `users.manager` 2315 → **1615ms**、`ldap.service` 2757 → **2051ms**、
  `skill_package_store` 8068 → **7217ms**；三者与「`sys.modules['psycopg']=None`」屏蔽基线
  （1694 / 2183 / 7684ms）基本持平，模块级 psycopg 成本已消除。
  psycopg 每进程只付一次，整机收益约 0.6–0.8s，三处数字不可相加。
  导入冒烟：三模块导入后 `'psycopg' in sys.modules` 为 `False`。
  `pytest tests/unit/users tests/unit/skills tests/unit/auth -q` → **352 passed, 2 skipped**（163s）。
  ruff check/format：`users/manager.py` 全绿；`skill_package_store.py` check 全绿
  （format 差异为 HEAD 既有）；`ldap/service.py` 仅剩 HEAD 既有的 1 条 I001
  （`ldap.client` 长导入行换行，已用 `git show HEAD:` 版本复现确认与本次改动无关）。
- 剩余候选（未改，需单独判断）：`infra/agents/experts/published_creation.py` 仍是模块级
  `try: from psycopg import IntegrityError`，其用途是「任一完整性错误 → slug 占用」，
  与 `is_pg_unique_violation`（仅唯一冲突）语义不同，不能直接替换；
  `api/routers/user_groups.py::_unique_kind` 是函数内惰性导入，按 AGENTS.md
  「路由不得直接 import `infra/db/repos`」保留不改。
- 仍红（与本次改动无关，未动）：`infra/agents/middleware/conversation_context.py`
  `__all__` 里的 `render_context_block` 在全仓无定义（F822，`make lint` 因此红）；
  全仓 I001 25 条散落在 HEAD 既有文件（`manager.py` 126/474/973 等），属历史漂移。

### 待拍板（沿用第十六轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。


## 巡检派单（2026-12-06 04:05）：第十八轮（前端在跑，仅后端动工）

> 巡检结论：**前端线仍在运行中**——最后写入 03:01–04:04（`GlassLens/settings.ts` 04:04:03、
> `GlassLens/index.tsx` 03:06、`styles/glass.css` 与 `mobile/mobile.css` 03:01、
> `styles/tokens.generated.css` 02:37），dev server 自 02:37 起跑在 5173；
> 巡检时无 tsc / vitest 在途，但落盘间隔为分钟级，按约定**不派活、不打断、不碰 dashboard/**。
> 后端线最后落盘 12-06 00:21–00:27（第十七轮），空闲约 3.5 小时，本轮只做后端。
> 环境：18080 实例仍在跑（12-05 20:54 启动），未重启。仍不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮（AgentManager 运行时面拆 mixin + 清 F822）

- [x] 新增 `infra/agents/runtime_access.py::AgentRuntimeMixin`（119 行），把
  「Bootstrap state」与「Runtime access」两段原样搬入：`is_bootstrapped` / `get_agent` /
  `_unavailable_error` / `ensure_dispatchable` / `_require_live_agent` / `_has_usable_model`。
  这些方法只回答「这个 agent 跑没跑、没跑是哪种失败」，彼此内聚，且 `get_agent` /
  `_unavailable_error` / `_require_live_agent` 在 `manager_base.py` 已有跨 mixin 桩。
- [x] `manager.py` 删除上述 6 个方法（约 90 行，现 914 行），把 `AgentRuntimeMixin`
  插在 `AgentReadsMixin` 之后、`AgentManagerBase` 之前（MRO 位置 17/20）；
  清掉搬移后不再使用的 `HarnessAgent` 导入。公开签名与调用点不变。
- [x] 顺带清掉 `infra/agents/middleware/conversation_context.py` 的 F822：
  `__all__` 里的 `render_context_block` 在全仓无定义、无引用（`grep` 全仓仅命中 `__all__`
  自身），从 `__all__` 移除，`make lint` 不再因该条报错。
- 验证（已完成）：
  - 导入冒烟：`AgentManager.__mro__` 20 项，`AgentRuntimeMixin` 位置 17；
    `get_agent` / `_unavailable_error` / `is_bootstrapped` / `ensure_dispatchable`
    的 `__qualname__` 均归属 `AgentRuntimeMixin`。
  - ruff：`runtime_access.py` check + format 全绿；`conversation_context.py` 全绿；
    `manager.py` 仅剩 HEAD 既有的 3 条 I001（`tools_disabled_set`、`thread_cleanup` 内联导入、
    `_apply_team_host_config`）与 2 处 format 差异，均与本次改动无关（已用 `ruff format --diff` 确认）。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py
    tests/unit/agents/test_conversation_context_middleware.py -q` → **224 passed, 1 skipped**
    （410.49s），覆盖 `ensure_dispatchable` / `is_bootstrapped` 的既有用例。
- 剩余候选（未改）：`manager.py` 还剩「Exposed stores & paths（11 个只读属性）」
  「Thread model overrides」「Internal — agent startup & workspace seeding」三段可继续拆；
  三段都属独立 concern，下一轮可任选其一继续。全仓 25 条 I001 历史漂移仍在（不在本线范围）。

### 待拍板（沿用第十七轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。


### 后端线第十九轮（Exposed stores & paths 拆 AgentStoresMixin）

- [x] 新增 `infra/agents/stores.py::AgentStoresMixin`（92 行），把「Exposed stores & paths
  (read-only accessors)」整段原样搬入：11 个只读属性（`providers` / `host_models` /
  `security` / `acp_settings` / `tool_guard_rules` / `langfuse` / `decision` /
  `media_generation` / `paths` / `harness_manager` / `happyclaw_config`）与
  `assert_agents_deletable`。11 个属性都只是 `self._xxx` 的透传，`assert_agents_deletable`
  只是 `_teams.assert_can_delete_agent` 的循环，属于同一 concern「把管理器内部持有的
  store / 路径按只读方式暴露」。
- [x] `manager.py` 删除上述 12 个成员（约 53 行，914 → 862 行），把 `AgentStoresMixin`
  插在 `AgentRuntimeMixin` 之后、`AgentManagerBase` 之前（MRO 位置 18/21，`__mro__` 20 → 21 项）；
  顶部在 `store_reclaim` 之后补 `from happyclaw.infra.agents.stores import AgentStoresMixin`
  （按现有 ASCII 排序风格）。公开签名、返回类型、docstring 与函数体逐字未改，调用点不变。
- [x] `manager_base.py` 无需改动：本轮涉及的 12 个跨 mixin 属性
  （`_teams` / `_providers` / `_host_models` / `_security` / `_acp_settings` /
  `_tool_guard_rules` / `_langfuse` / `_decision` / `_media_generation` / `_paths` /
  `_harness_manager` / `_config`）在类体 44–63 行已有桩，全部就位。
- [x] 搬移后无孤儿 import：`ProviderStore` / `HostModelFactory` / `SecuritySettingsStore` /
  `ACPSettingsStore` / `ToolGuardRulesStore` / `LangfuseSettingsStore` /
  `DecisionSettingsStore` / `MediaGenerationSettingsStore` 在 `__init__` 与
  `replace_persistence` 仍在实例化；`PathLayout` / `HappyClawConfig` 仍在 `__init__` 签名；
  `HarnessAgentManager` 仍在 `boot` 实例化；`Sequence` 仍被 `_dsh_plugin_tools` 使用。
- 验证（已完成）：
  - 导入冒烟：`len(M.__mro__)` = **21**（改前 20）；
    `M.providers.fget.__qualname__` = **AgentStoresMixin.providers**、
    `M.assert_agents_deletable.__qualname__` = **AgentStoresMixin.assert_agents_deletable**。
  - ruff：`stores.py` check + format 全绿；`manager_base.py` 全绿；`manager.py` 仅剩 HEAD 既有的
    3 条 I001（`tools_disabled_set` 128 行、`_dsh_sandbox_root` 内联导入 478 行、
    `_apply_team_host_config` 835 行）与 2 处 format 差异（`tools_disabled_set`、
    `_apply_team_host_config` 的函数内长导入行换行），已用 `ruff format --diff` 确认与本次改动无关。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py -q`
    → **216 passed, 1 skipped**（277.63s）。
  - `git diff --stat -- src/happyclaw/infra/agents`：本轮只新增 `stores.py`（未跟踪）并改
    `manager.py`；`manager_base.py` 的既有差异来自前几轮，本轮未再触碰。
- 剩余候选（未改）：`manager.py` 还剩「Thread model overrides」「Internal — agent startup &
  workspace seeding」两段可继续拆；前者（`get/set/clear_thread_model` + 三条 fallback 模型解析）
  与后者（`_complete_create_bootstrap` / `_agent_config_dict` / `_seed_expert_template`）
  各自内聚，下一轮可任选其一。
- 发现但与本次无关（未动）：`_dsh_sandbox_root` 的函数内长导入行虽带 `# noqa: PLC0415`
  仍触发 I001，属 HEAD 既有历史漂移，全仓同类 I001 仍在（不在本线范围）；
  `manager.py` 内联导入 `from happyclaw.config import HappyClawConfig as _HappyClawConfig`
  与顶部 TYPE_CHECKING 的 `HappyClawConfig` 同名不同绑定，因前者仅在 `__init__` 内生效，
  目前无冲突，未改。

## 巡检派单（2026-12-06 20:05）：前端在跑，后端第二十轮（Thread model mixin）

> 巡检结论：**前端线仍在推进，未派活**——`dashboard/` 最后批量落盘 19:10（圆角 token 收敛），
> `vite` dev server（PID 37996）在 5173 监听；按约定不碰 `dashboard/`、不打断。
> 后端线最后落盘 08:09–08:19（第十九轮 `stores.py` + 台账），到本轮巡检空闲约 11.7 小时，
> 无 pytest / ruff 在途；18080 无监听。本轮只动后端，仍保持本地工作区，不提交、不推送、
> 不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

### 后端线第二十轮（Thread model overrides 拆 AgentThreadModelMixin）

- [x] 新增 `infra/agents/thread_models.py::AgentThreadModelMixin`（约 55 行），把
  「Thread model overrides」整段原样搬入：`get_thread_model` / `set_thread_model` /
  `clear_thread_model`、`_resolve_configured_fallback_model_ref`（不含运行期健康过滤）、
  `resolve_fallback_model_ref`（按健康度回落）、`is_auto_route_model_available`。
  这 6 个方法同属一个 concern：先回答「本线程指定了哪个模型」，再回答「自动路由现在
  能用哪个模型」，都只读 `_harness_manager` / `_repos.settings_repo` / `_providers` /
  `_model_health`，没有独立状态。
- [x] `manager.py` 删除上述 6 个方法（约 40 行，862 → 824 行），把 `AgentThreadModelMixin`
  插在 `AgentRuntimeMixin` 之后、`AgentStoresMixin` 之前（MRO 位置 19/22，`__mro__` 21 → 22 项）；
  顶部在 `stores` 之后补 `from happyclaw.infra.agents.thread_models import AgentThreadModelMixin`
  （按现有 ASCII 排序风格）。函数体、签名、docstring 逐字未改；`_resolve_configured_fallback_model_ref`
  在 `manager_base.py` 的既有桩继续生效，`harness_config.py` / `reload.py` / `dispatch.py` /
  `gateway` 各位调用点均走 `self.`，无需改调用。
- [x] 同段父级注释「Chat / invoke — stream, call, HITL, thread model overrides」收窄为
  「Chat / invoke — stream, call, HITL」，避免与新 mixin 重复描述。
- 验证（已完成）：
  - 导入冒烟：`len(M.__mro__)` = **22**（改前 21）；6 个方法 `__qualname__` 全部为
    `AgentThreadModelMixin.*`。
  - ruff：`thread_models.py` check + format 全绿；`manager.py` 仍只剩 HEAD 既有的 3 条 I001
    （`tools_disabled_set` / `_dsh_sandbox_root` 内联导入 / `_apply_team_host_config`，行号随
    删除平移）与 2 处 format 差异（同两处函数内长导入行换行），已用 `ruff format --diff`
    确认与本次改动无关；本轮新增的 import 行不在报错范围内。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py -q`
    → **216 passed, 1 skipped**（314.22s），含 `test_auto_route_fallback_skips_model_in_cooldown`。
  - `git status`：本轮只新增未跟踪 `thread_models.py` 并改 `manager.py`，未触碰 `dashboard/`、
    `manager_base.py` 及其他文件。
- 剩余候选（未改）：`manager.py` 还剩「Internal — agent startup & workspace seeding」
  （`_complete_create_bootstrap` / `_agent_config_dict` / `_seed_expert_template`，约 85 行）
  可拆；「Internal — validation」只有单个 `_assert_agent_name_available`，暂不值得单独成文件。
  下一轮可接 startup & seeding 段。

## 巡检派单（2026-12-07 00:20）：空闲后第二十一轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-06 21:19–21:21（`styles/glass.css` +
> `specs/liquid-glass/tasks.md` T18 多层玻璃控件），后端最后落盘 12-06 20:02–20:10
> （第二十轮 `thread_models.py` + 台账）。到本轮巡检两条线分别空闲约 2.7 / 4 小时，
> 巡检时无 pytest / tsc / vitest 在途；`vite` dev server（PID 37996）仍在 5173 监听；
> 18080 无监听，未擅自拉起。两条线各派一个可独立验证节点；仍保持本地工作区，
> 不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

### 前端线本轮（NodeOverview 文案本地化）

- [x] `pages/Control/CloudHosts/components/NodeOverview.tsx` 中文直写收口
  - 新增 `cloud.nodeOverview.*` 12 个键（zh/en 同键同占位符）：5 个健康档位（在线/偏高/告警/离线/未知）、
    占比条 `aria-label`、悬浮标题（`{{label}} {{count}} 台` vs `{{label}} {{count}} nodes`）、
    空态、内存/磁盘指标名、核数（`{{count}} 核` vs `{{count}} cores`）。
  - 模块级 `HEALTH_LABEL` 改为 `HEALTH_LABEL_KEY` 键表；`NodeStatusSummary` / `NodeGrid`
    各自 `useTranslation()`；组件导出与 props 签名不变，`index.tsx` 调用点无需改动。
  - 保留不改：`CPU` 专有名词、`—` 占位符、`↓/↑` 箭头、`${row.name} · ${row.ip}` 数据标题、代码注释。
- 验证：`npx tsc -b` 退出码 0；`npx prettier --check` 对本文件与 zh/en 两包全绿；
  `npx eslint src/pages/Control/CloudHosts/components/NodeOverview.tsx` 退出码 0；
  `pytest tests/unit/i18n -q` → **96 passed**（键集一致、占位符一致、无悬空引用）。
- 剩余：同目录 `NodeDetailDrawer`（29 行中文）、`MetricHeatmap`（7）、`NodeDashboard` 等
  可继续同法收口；`ClusterDashboard` 已清零（仅剩注释）。两条拍板项未变（Home 微标签、adminUsers 残键）。

### 后端线本轮（AgentManager 的 startup & seeding 段拆成 mixin）

- [x] 新增 `infra/agents/startup.py::AgentStartupMixin`（117 行），把 `manager.py` 中
  「Internal — agent startup & workspace seeding」整段 3 个方法原样搬出：
  `_complete_create_bootstrap`、`_agent_config_dict`、`_seed_expert_template`。
  `manager.py` 删除该段 88 行后为 734 行；同时移除搬移后不再使用的
  `parse_config_json` / `overlay_skill_package_ids` 导入。
  `AgentManager` 基类列表把 `AgentStartupMixin` 插在 `AgentThreadModelMixin` 之后、
  `AgentStoresMixin` 之前（MRO 22 → 23 项）；函数体、签名、docstring 逐字未改，
  `manager_base.py` 的既有桩保持不变。
- 验证：
  - 导入冒烟：`len(AgentManager.__mro__)` = **23**（改前 22），`AgentStartupMixin` 位于 MRO 第 19 位；
    3 个方法的 `__qualname__` 全部为 `AgentStartupMixin.*`。
  - ruff：`startup.py` check + format 全绿；`manager.py` 仍只剩 HEAD 既有的 3 条 I001
    （`tools_disabled_set` / `thread_cleanup` 内联导入 / `_apply_team_host_config`），
    与本次改动无关。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py -q`
    → **216 passed, 1 skipped**（485.59s），含 `test_seed_expert_template_writes_workspace_files`；
    另跑 `-k "seed_expert or config_dict or bootstrap"` → 16 passed。
  - `git status`：本轮只新增未跟踪 `startup.py` 并改 `manager.py`，未触碰 `dashboard/`
    （前端线改动单独落在 `dashboard/` 三个文件）。
- 剩余候选（未改）：`manager.py` 还剩「connector identity helpers」
  （`_connector_uid_for` / `_install_team_host_dispatch` / `_agently_write_interrupts` 等，约 90 行）
  可继续拆；「Internal — validation」只有单个 `_assert_agent_name_available`，暂不值得单独成文件。
  下一轮可接 connector identity helpers 段。

## 巡检派单（2026-12-07 04:05）：空闲后第二十二轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 00:14（`NodeOverview.tsx` + zh/en），后端最后落盘
> 12-07 00:12（第二十一轮 `startup.py` + `manager.py`），台账 00:21。到本轮巡检两条线各空闲约 3.8 小时；
> 巡检时无 pytest / tsc / vitest 在途；`vite` dev server（PID 37996）仍在 5173 监听，18080 无监听，未擅自拉起。
> 两条线各派一个可独立验证节点；仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮（connector identity helpers 拆 AgentConnectorIdentityMixin）

- [x] 新增 `infra/agents/connector_identity.py::AgentConnectorIdentityMixin`（123 行），把
  「Internal — connector identity helpers」整段 5 个方法原样搬入：`_connector_uid_for`、
  `_install_team_host_dispatch`、`_agently_write_interrupts`、`_merge_agently_write_interrupts`、
  `_apply_team_host_config`。同属一个 concern：先回答「该 agent 的 connector 归属是谁」，
  再把 connector / 团队宿主相关的片段贴到 harness 配置上，均无独立状态。
- [x] `manager.py` 删除该段 92 行（734 → 642 行），把 `AgentConnectorIdentityMixin` 插在
  `AgentStoresMixin` 之后、`AgentManagerBase` 之前（MRO 位置 22/24，`__mro__` 23 → 24 项）；
  顶部在 `backend_spec` 之后补 import（按 ASCII 排序）。函数体、签名、docstring 逐字未改，
  `lifecycle.py` / `harness_config.py` / `pool.py` / `connectors.py` 的调用点全走 `self.` / `manager.`，未改。
- [x] 搬移后清理孤儿 import：`replace`（仅该段使用）、`AgentRow`（TYPE_CHECKING，仅该段使用）；
  `_HARNESS_AGENT_CONFIG_FIELDS` 保留（模块级 `tools_disabled_set` 仍用）。`HarnessAgentConfig`
  以显式自别名 `import HarnessAgentConfig as HarnessAgentConfig` 保留在 manager 命名空间
  （与既有 `validate_custom_agent_id as validate_custom_agent_id` 同风格），原因是
  `test_on_provider_changed_adds_new_provider` 以 `happyclaw.infra.agents.manager.HarnessAgentConfig`
  为 monkeypatch 目标，拆文件后不能改变该符号的可达性。
- [x] `manager_base.py` 补 `_team_processor: Any | None` 属性桩与 `_agently_write_interrupts` 抽象桩
  （两个方法在 `connectors.py` / 本文件内已有跨 mixin 调用；`manager.py` 的 `set_team_processor`、
  `teams` 属性仍读该属性）。
- 验证：
  - 导入冒烟：`len(AgentManager.__mro__)` = **24**（改前 23）；5 个方法 `__qualname__`
    全部为 `AgentConnectorIdentityMixin.*`。
  - ruff：`connector_identity.py` / `manager_base.py` check + format 全绿；`manager.py` 仅剩 HEAD
    既有的 2 条 I001（`tools_disabled_set` 内联导入、`thread_cleanup` 内联导入）与 1 处 format
    差异（`tools_disabled_set` 长导入换行），已用 `ruff format --diff` 确认与本次改动无关。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py -q`
    → **216 passed, 1 skipped**（433.57s）。首跑曾 1 failed（上面那条 monkeypatch 目标缺失），
    补自别名后全量复跑通过。
  - `git status`：本轮只新增未跟踪 `connector_identity.py` 并改 `manager.py` / `manager_base.py`，
    未触碰 `dashboard/`。
- 剩余候选（未改）：「Internal — validation」只剩单个 `_assert_agent_name_available`（3 行），
  不足以单独成文件；`manager.py` 已从 914 行降到 642 行，剩余的 `__init__` / 生命周期 /
  档位分发属于管理器本体，继续拆收益递减，可转入性能与单人化收口。

### 前端线本轮（NodeDetailDrawer 文案本地化 + footer 时钟时区收口）

- [x] `pages/Control/CloudHosts/components/NodeDetailDrawer.tsx` 中文直写收口
  - 新增 `cloud.nodeDetail.*` 29 个键（zh/en 同键同占位符）：4 个状态标签、6 条 note 文案、
    6 个 meta 标签、2 种采样状态、`ariaLabel`（`{{name}}` 占位）、eyebrow、close、badge、
    resourceTitle、networkRow、help、footerEsc、openFull，以及 metricMem / metricDisk。
  - 模块级 `STATUS_LABEL` 改为 `STATUS_LABEL_KEY`；`METRIC_ROWS` 增加 `labelKey`（`CPU` 作为
    专有名词保留字面量）；`noteBody` 从模块级纯函数收进组件内闭包读 `t`；组件导出与 props 签名不变。
- [x] 顺带修 footer 时钟：`new Date().toLocaleTimeString("zh-CN", { hour12: false })`
  → `formatServerHourMinute(new Date(), useServerTimezone())`。原写法既写死中文 locale，也绕过了
  服务器时区约定；现与 `CloudOverviewBoard` 一致。视觉变化仅「HH:mm:ss」→「HH:mm」。
- 验证：`npx tsc -b` 退出码 0；`npx eslint` 该文件退出码 0；`npx prettier --check` 该文件与
  zh/en 两包全绿；`pytest tests/unit/i18n -q` → **96 passed**（键集一致、占位符一致、无悬空引用）；
  `npx vitest run src/a11y.guard.test.ts src/locales/localeParity.test.ts` → **17 passed**。
- 剩余：CloudHosts 目录剩余中文命中已只剩注释、`t()` 兜底文案、`[当前云服务器]` 上下文头
  （与后端提示词共用的数据契约，不能本地化）与 `NodeDetailView` 的双语地域表；`MetricHeatmap` /
  `MetricTrendChart` / `NodeDetailView` 内仍有不带 timeZone 的 `toLocaleTimeString`（图表刻度），
  可并入下一轮「时间口径统一」；两条拍板项未变（Home 微标签、`adminUsers` 残键）。

## 巡检派单（2026-12-07 08:07）：空闲后第二十三轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 00:14（第二十二轮 `NodeDetailDrawer.tsx` +
> zh/en），后端最后落盘 12-07 00:12–00:26（第二十一/二十二轮 `startup.py` / `connector_identity.py`
> + `manager_base.py`），台账 04:26。到本轮巡检两条线分别空闲约 8 / 7.7 小时；巡检时无
> pytest / tsc / vitest 在途；`vite` dev server（PID 37996）仍在 5173 监听；18080/8098/8099
> 均无监听，未擅自拉起 18080。两条线各派一个可独立验证节点；仍保持本地工作区，不提交、
> 不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」早于当前日期，本轮继续按巡检执行，仍需确认口径。
> 环境：C 盘 10.8GB / E 盘 140.1GB 可用（C 盘偏紧，大跑测试前需留意）。

### 前端线本轮（MetricHeatmap / MetricTrendChart 时间口径统一）

- [x] 按台账第二十二轮遗留「图表刻度裸 `toLocaleTimeString`」收口（AGENTS.md 时间规则）：
  - `MetricHeatmap.tsx`：tooltip 时间与三段轴标签改 `formatServerHourMinute(date, timeZone)`（HH:mm），
    tooltip 日期前缀改 `formatServerYmd`（YYYY-MM-DD，与 NodeDetailView 口径一致）；
    `useMemo` deps 补 `timeZone`。
  - `MetricTrendChart.tsx`：`formatTick` 增加第三参 `timeZone`，时钟段改 `formatServerHourMinute`；
    月/日段原用 `getMonth()/getDate()`（浏览器本地时区，与时钟段口径互相矛盾），顺带修正为
    解析 `formatServerYmd`；`TrendTooltip` 增 `timeZone` prop，XAxis tickFormatter / focusLabel /
    tooltip 三处调用点全部传入；组件经 `useServerTimezone()` 取值。
  - `NodeDetailView` 复核：`clock()` 已带 `timeZone`（line 310–316，第十三轮已修），本轮未动；
    第二十二轮台账把其列为残留属记录过期。
  - 展示粒度不变（HH:mm 与 M/D），仅时区口径统一到服务器时区。
- 验证：`npx tsc -b` 退出码 0；`npx eslint` 两文件退出码 0；`npx prettier --check` 两文件全绿
  （两文件 HEAD 本身带既有格式债，随本轮 `--write` 归一，与第十三至十五轮处理方式一致）；
  `pytest tests/unit/i18n -q` → **96 passed**；`npx vitest run src/a11y.guard.test.ts` → **13 passed**。
- 剩余：CloudHosts 目录中文直写收口只剩注释、`t()` 兜底文案、`[当前云服务器]` 数据契约头与
  `NodeDetailView` 双语地域表（均不可本地化）；两条拍板项未变（Home 微标签、`adminUsers` 残键）。

### 后端线本轮（T6.2 遗留复查：改后 importtime 全启动捕获）

- [x] 按 T6.2 遗留指示「先用改后 importtime 重查 agent_mcp / mfa 是否仍被其他 deferred 路径拉起」
  完成只读捕获：新隔离 home `E:\HAPPYclaw\.perf\home-r23`、127.0.0.1:8098、
  `python -X importtime -m happyclaw run`，依次打首 `/api/health`（23.1s）与 `/api/agents`
  （60.8s，新家首启含迁移与全量冷读，数值不做横向比较），结束后立即停止实例并留证。
  原始捕获 `E:\HAPPYclaw\.perf\importtime-r23.txt`（2753 行），解析器 `parse-importtime-r23.py`
  （以 uvicorn「Application startup complete」为锚点切分监听前/后窗口）。
- 结论（结构性，不受冷读噪声影响）：
  - **`happyclaw.infra.agent_mcp` / `webauthn` / `docx` / `psycopg`：全捕获零导入**——12-02 三路由
    延迟导入、12-03 workspace doc_edit/docx 延迟导入、12-05/12-06 psycopg 惰性收敛全部保持有效
    （本 venv 已装 psycopg，完整启动路径仍未导入）。
  - `users.manager`（mfa 链）残留 cum 302ms，量级轻微，不再单列。
  - **`mcp` 包（cum ≈3.1s）由 `happyclaw_harness.middleware.filesystem_guard` 拉起**（harness 链内），
    与 qcc 无关；`connectors.qcc` cum 仅 34ms（其导入时 mcp/httpx 已被 harness 链付过）。
    「qcc 的 mcp 模块级导入」候选不成立，从编辑点清单移除。
  - `happyclaw_gateway`（1.58s）经 `agent_runtime → gateway.media` 随 harness 临界链支付。
  - 监听后剩余大头仍是 harness→langchain 临界链（`happyclaw_harness.middleware` cum 14.8s，
    其中 `client_tool_search` / `tool_search` 占 10.4s），属 happyclaw-harness 仓库边界。
- 判定：**T6.2 在本仓库边界内的编辑点已穷尽，本轮未改任何代码**（遵循「无基线不改动、无收益即
  回退」纪律；只读探针本身即本轮交付）。后续若继续压启动：要么走 T7.2 harness 仓库低风险护栏点
  （需拍板），要么接受现状——`/api/health` 不被该链阻挡，agents 首请求的长等待已有「监听后
  延迟挂载」语义兜底。
- 验证：探针产物全部落盘 `.perf/`（importtime-r23.txt、stdout log、解析器、home-r23、
  run-importtime-r23.ps1 留档）；`git status` 本轮后端无新增改动（src/ 零触碰）。

## 巡检派单（2026-12-07 12:05）：空闲后第二十四轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 08:15（第二十三轮 `MetricTrendChart.tsx` /
> `MetricHeatmap.tsx`），后端最后落盘 12-07 04:15（第二十二轮 `connector_identity.py` +
> `manager.py` / `manager_base.py`），台账 04:26。到本轮巡检两条线分别空闲约 3.8 / 8 小时；
> 巡检时无 pytest / tsc / vitest 在途；`vite` dev server（PID 37996）仍在 5173 监听，
> 18080 无监听，未擅自拉起。两条线各派一个可独立验证节点；仍保持本地工作区，不提交、
> 不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」早于当前日期近一个月，本轮继续按巡检执行，仍需确认口径。
> 环境：C 盘 11.1GB / E 盘 140.1GB 可用。

### 后端线本轮（F 类静态问题收口：1 F821 真隐患 + 13 F401 + 2 F841 + 1 F541）

- [x] 全仓 `ruff check --select F*` 复核：F 类共 17 处（13 F401、1 F821、2 F841、1 F541），
  另有 1 处刻意 E402（见下）。
- [x] F821 真隐患：`infra/plugins/runtime/happyclaw_plugin.py::_capabilities` 的注解用了
  `Mapping` 但未导入，目前靠 `from __future__ import annotations` 掩盖（任何运行期类型注解
  求值都会 NameError）；补 `from collections.abc import Iterable, Mapping, Sequence`。
- [x] 13 处 F401 死导入移除：`api/deps.py`（`Any`）、`api/routers/update.py`（`parse_version`）、
  `api/routers/usage.py`（`cast`）、`infra/backup/service.py`（`AUTO_BACKUP_JOB_ID` /
  `run_auto_backup` / `update_server_backup_config`）、`infra/config_service.py`（`Any`）、
  `infra/control/connector/state.py`（`asyncio`、`field`）、`infra/dsh/compat/registry.py`
  （`Sequence`、`discover_samples`）、`infra/market/http.py`（`os`）、`infra/usage/report.py`
  （`BytesIO`）。逐一核对均为真死导入：backup 三符号的实际消费方是 `api/routers/backup.py`
  （直接从 `auto.py` 导入，不经 service.py）；`registry.discover_samples` 全仓无外部经
  registry 消费，也无非测代码 monkeypatch 目标。
- [x] 2 处 F841：`backup/service.py::update_auto_settings` 的 `backup = settings.to_config()`
  兼作校验（畸形 settings 在此抛错），保留调用、去掉绑定并补一行注释；
  `config_service.py::update_backup` 的 `config = self.load()` 为纯读且方法末尾 `reload()`
  会重新加载，整行删除。
- [x] 1 处 F541：`dsh/compat/switch.py` 的 `f"dsh:*"` → `"dsh:*"`。
- 未动：`src/happyclaw/__init__.py:23` 的 E402 为刻意设计（`OCTOP_*` 环境别名与启动时序
  捕获必须先于重型导入，文件头有注释说明），保留不改。
- 验证：
  - `ruff check src/happyclaw --select F401,F811,F821,F841,F541,E402` 全仓仅剩上述刻意
    E402 一条，F 类 0 条；触碰的 11 个文件按仓库配置复查无新增问题（文件内剩余 8 条
    UP017/UP037/UP035 为 HEAD 既有债，未扩 scope）。
  - 导入冒烟：deps / update / usage 路由、backup.service、config_service、connector.state、
    market.http、usage.report、dsh compat switch+registry、plugins.runtime.happyclaw_plugin
    全部导入成功。
  - `pytest tests/unit/backup tests/unit/test_config_service.py tests/unit/api/test_backup_verify.py
    tests/unit/api/test_backup_restore_rehydrate.py tests/unit/api/test_backup_route_prefixes.py
    tests/unit/api/test_update_router.py tests/unit/api/test_update_store.py
    tests/unit/test_usage_thread_totals.py tests/unit/db/test_usage_window.py
    tests/unit/connector/test_connector.py tests/unit/test_connectors.py
    tests/unit/test_plugin_manager.py tests/unit/infra/setup/test_self_update.py
    tests/unit/infra/dsh -q` → **506 passed, 1 skipped, 1 failed**（352s）。
  - 唯一失败 `tests/unit/infra/dsh/test_llm_routing.py::test_version_mismatch_warns_and_is_reported`
    为环境漂移：venv 内 happyclaw-harness 已升到 1.0.14，该用例首行要求「已装 harness 即
    守卫基线版本（1.0.9）」，改前即红；属下方待拍板项「harness 版本守卫与 parity fixtures」，
    与本轮改动无关（本轮未触碰 `dsh/llm` 与版本守卫路径）。
- 剩余候选（未改）：全仓 config 口径 ruff 仍有约 150 条历史债（46 I001、21 UP035、
  15 UP017、13 SIM105 等），均为 HEAD 既有；其中大部分可 `--fix`，但涉及约 60 个文件，
  会显著膨胀当前 330 文件规模的未提交工作区差异，建议放到「出包放行后、提交前」的
  `make format-all` 环节统一归一，不单独成轮。

### 前端线本轮（eslint 清债：1 error + 7 失效 disable 指令；i18n / 时区两项复核均无改动点）

- [x] `plugins/dshCompat/loaderShim.test.tsx:162` 的 `(globalThis as any).__tapResult` 类型化为
  `{ __tapResult?: { code?: string } }`（全前端唯一 `no-explicit-any` error）；
  修复后 `npm run lint` 由红转绿。
- [x] 移除 7 处 eslint 自报 unused 的 disable 指令（纯注释行删除，无行为变化）：
  `SessionList.perf.test.tsx` ×2（no-console）、`loaderShim.test.tsx` ×3（no-console）、
  `loaderShim.tsx` ×1（no-new-func）、`Experts/index.tsx` ×1（exhaustive-deps）。
- [x] 复核一（i18n 收口范围）：用括号配对扫描（排除 `t()` 兜底与注释）复查候选组件——
  `DesktopPanel` / `ModelListEditor` / `SkillRecordGuideModal` / `PhoneAccess` 均 0 处裸中文；
  `BrowserAiPanel` 仅剩「结束/确认」输入匹配关键词表（数据契约，不本地化）；`Voice` 剩
  「冰糖/茉莉」为语音 ID 数据值；`components/BackendBuilder.tsx` 有 11 处裸中文但当前无任何
  消费方（仅 a11y 守卫测试以字面量白名单引用），本轮不动，留档。
- [x] 复核二（时区口径）：全前端 `toLocaleTimeString|toLocaleDateString` 仅剩 4 文件 7 处，
  逐一核对均已在 options 内带 `timeZone`（`Weather` 经 `weatherDate` 入参、`NodeDetailView`
  的 `clock()`、`DeviceLink`、`formatMessageTime` 本体），全前端时间口径合规，无改动点。
- 验证：`npx tsc -b` 退出码 0；`npx eslint .` → **0 errors / 78 warnings**（改前
  1 error / 85 warnings；剩余 78 条全部为 react-hooks/exhaustive-deps 既有警告，补依赖可能
  改变副作用时序，不机械修复）；`npx vitest run src/plugins/dshCompat/loaderShim.test.tsx
  src/pages/Chat/components/SessionList.perf.test.tsx src/a11y.guard.test.ts` → **23 passed**；
  prettier 对触碰的 `loaderShim.test.tsx` / `loaderShim.tsx` / `Experts/index.tsx` 三文件
  `--write` 归一（经 HEAD 版本 stdin 对比确认三文件在 HEAD 即带既有格式债，处理方式与
  第十三至二十三轮一致）。
- 剩余：78 条 exhaustive-deps 警告需逐条人工判断，不建议批量处理；`BackendBuilder` 若后续
  复用需先做 i18n 收口；两条拍板项未变（Home 微标签、`adminUsers` 残键）。

### 待拍板（沿用第二十三轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（本轮 dsh 版本守卫测试的红即此项环境漂移的表现，
  venv 内 harness 1.0.14 vs 基线 1.0.9）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」早于当前日期近一个月；若该截止时间仍有效，本线应停止派单，
  请确认口径。



## 巡检派单（2026-12-07 14:30）：空闲后第二十五轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 12:20（第二十四轮 eslint 清债 + i18n/时区复核），
> 后端最后落盘 12-07 12:35（第二十四轮 F 类静态问题收口），台账 12:42。到本轮巡检两条线分别
> 空闲约 2.2 / 2.1 小时；巡检时无 pytest / tsc / vitest 在途；`vite` dev server（PID 37996）
> 仍在 5173 监听，18080 无监听，未擅自拉起。两条线各派一个可独立验证节点；仍保持本地工作区，
> 不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。
> 环境：C 盘 10.6GB / E 盘 140.1GB 可用。

### 后端线本轮（manager.py DSH 薄转发方法搬入独立 mixin）

- [x] 将 manager.py 中 10 个 DSH 薄转发方法（全部为 `return self._dsh().xxx()` 形式）原样搬入
  新增的 `infra/agents/dsh_thin.py::AgentDshThinMixin`，与前十几轮拆 mixin 的模式完全一致。
- 搬移清单（manager.py → AgentDshThinMixin）：
  - `set_dsh_transport_factory`（DSH transport 覆写 setter）
  - `_dsh`（DSH 协调器按需入口，含内联延迟导入 `attach_dsh_runtime`）
  - `_dsh_prompt_store` / `_install_dsh_llm` / `dsh_llm_status`（LLM wiring 三件套）
  - `register_dsh_tool_provider` / `dsh_tools_status`（S2 工具装配入口）
  - `_dsh_sandbox_root`（带 try/except 保护 + 内联延迟导入的 sandbox 工作区解析，保持独立
    实现而非转发——caller/tests 可能 monkeypatch 该 hook，不能丢在 manager_base 桩上）
  - `_dsh_runtime_tools` / `_dsh_plugin_tools`（工具装配尾部转发）
- manager.py 头部加 import、MRO 加 `AgentDshThinMixin`（MRO 24 → 25，继承顺序：
  `AgentBackendSpecMixin → AgentDshThinMixin → AgentMcpMixin`）。
- 孤儿 import 清理：manager.py 的 `from collections.abc import AsyncIterator, Sequence`
  → `from collections.abc import AsyncIterator`（`Sequence` 只被搬走的 `_dsh_plugin_tools` 用）；
  dsh_thin.py 初始版本多加了无用的 TYPE_CHECKING `PathLayout`，立即移除。
- manager.py 行数：**642 → 592**（本轮净减 50 行，累计从原 2548 行降至 592 行，减幅 77%）。
- ruff 检查：`dsh_thin.py` / `manager_base.py` / `manager.py` 全绿（仅剩 HEAD 既有
  `tools_disabled_set` I001 长导入行，台账已记录不在本轮范围）。
- 验证：
  - 导入冒烟：`AgentManager.__mro__` 含 `AgentDshThinMixin`，`dsh_llm_status.__qualname__` =
    `AgentDshThinMixin.dsh_llm_status`，`_dsh_plugin_tools.__qualname__` 同上，MRO 长度 25。
  - `ruff check` 触碰文件仅剩 HEAD 既有 1 条 I001（`tools_disabled_set`），与搬移前一致。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_agent_registry.py
    tests/unit/agents/test_mcp_tool_cache.py tests/unit/agents/test_workspace_pool.py -q` →
    **228 passed, 1 skipped**（511s），与搬移前结果完全一致。
  - `pytest tests/unit/infra/dsh -q` → **134 passed, 1 failed**（失败即台账已记录的
    `test_version_mismatch_warns_and_is_reported` 版本守卫环境漂移，venv harness 1.0.14 vs
    基线 1.0.9，与本轮无关；本轮未触碰 dsh/llm 路径）。
- 剩余：manager.py 剩余 592 行主要为 `__init__` + setter 系列 + `boot/shutdown/restore_agents`
  生命周期 + 调用追踪 + 运行时辅助；台账（第二十二轮）已判定「继续拆收益递减」，保持原地。

### 前端线本轮（RemoteBrowser 录制启动提示 `t()` 化）

- [x] `pages/Control/RemoteBrowser/index.tsx` L839：`chatStore.appendPushMessage` 推送的录制启动
  提示为裸硬编码中文（含 Markdown 格式与表情符号），替换为 `t("browser.recordReplay.startPrompt")`。
- [x] zh/en 两 locale 包 `browser.recordReplay` 组新增 `startPrompt` 键：
  - zh：`🎬 录制已开始！\n\n请输入你的 **任务目标**（这将成为技能名称和触发关键词），例如："登录OA系统"、"查询天气"等。`
  - en：`🎬 Recording started!\n\nPlease enter your **task goal** (this will become the skill name and trigger keyword), e.g. "log into OA", "check the weather".`
- 验证：`npx tsc -b` 退出码 0；`pytest tests/unit/i18n -q` → **96 passed**（键集一致、占位符
  一致、无悬空引用）。本轮仅触碰 3 个文件，无需跑 vitest 全覆盖。
- 剩余：Control 目录中文直写收口已基本穷尽（第二十四轮已复核 DesktopPanel / ModelListEditor /
  SkillRecordGuideModal / PhoneAccess / BrowserAiPanel 均 0 或仅剩数据契约）；两条拍板项未变
  （Home 微标签、`adminUsers` 残键）；`BackendBuilder.tsx` 11 处裸中文无消费方，留档。

### 待拍板（沿用第二十四轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（dsh 测试红即此项环境漂移的表现）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- 截止时间「2026-11-12 19:30」已过期；若该截止时间仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-07 20:05）：空闲后第二十六轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 16:28（第二十五轮 RemoteBrowser 录制启动提示
> `t()` 化），后端最后落盘 12-07 16:14（第二十五轮 DSH 薄转发搬入 dsh_thin），台账 14:30。
> 到本轮巡检两条线分别空闲约 3.6 / 3.8 小时；巡检时无 pytest / tsc / vitest 在途；
> `vite` dev server 仍在 5173 监听，18080 无监听，未擅自拉起。两条线各派一个可独立验证节点；
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮（调用追踪搬入独立 mixin + 拆掉 shutdown 死代码）

- [x] mixin 契约只读审计（探针留档 `E:\HAPPYclaw\.perf\audit-mixins.py`、
  `audit-mixin-signatures.py`）：29 个类中 `AgentManagerBase` 的 57 个桩**全部有且仅有一处实现**，
  无「两个 mixin 同名覆盖」冲突；唯一签名差异 `_track_invocation` 是 `@asynccontextmanager`
  装饰器在 AST 上不可见导致的误报，运行期契约与桩一致。
- [x] 新增 `infra/agents/invocation.py::AgentInvocationMixin`，原样搬移 6 个方法：
  `is_agent_active` / `try_begin_history_backfill` / `end_history_backfill` /
  `_begin_invocation` / `_end_invocation` / `_track_invocation`。
- [x] manager.py MRO 24 → 26（`AgentHarnessConfigMixin` 之后插入 `AgentInvocationMixin`）；
  孤儿 import 清理（`AsyncIterator`、`asynccontextmanager` 已不再被 manager.py 使用）；
  **manager.py 592 → 529 行**（累计从 2548 行降至 529，减幅 79%）。
- [x] `manager_base.py` 补 `_ensure_reclaim_task` 桩：`_end_invocation` 搬进 mixin 后，
  该跨 mixin 调用只有在 base 里有声明才能在「单 mixin 视角」下通过 mypy --strict。
- [x] 清掉 `shutdown()` 中第二段重复等待：`self._reclaim_sweep_task` 被置 None 后立刻重读，
  永远为 None，是合流遗留的 4 行不可达代码；保留首段 try/except 语义与合并后的注释。
- 验证：
  - MRO / 行为冒烟（`E:\HAPPYclaw\.perf\smoke-invocation-mixin.py`）：MRO 26、6 个方法
    `__qualname__` 均落在 `AgentInvocationMixin`；backfill 占用期间新调用确实挂起、
    `end_history_backfill` 后恢复；`_track_invocation` 嵌套计数 2 → 1 → 0 正确。
  - `ruff check` / `ruff format --check`：`invocation.py`、`manager_base.py` 全绿；
    `manager.py` 仅剩 HEAD 既有的 1 条 I001（`tools_disabled_set` 长导入行）与既有格式债，
    与本轮改动无关。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_memory_slim.py
    tests/unit/api/test_chat_history.py tests/unit/gateway/test_global_processor_team.py -q`
    → **279 passed, 1 skipped, 1 failed**（1769s，E 盘冷读很慢）。
  - 唯一失败 `test_reload_agent_does_not_block_event_loop` 为**既有环境项**（台账 2026-12-05 已记录
    「串行下仍 TimeoutError，E 盘慢导致的时序超时」）：隔离复跑仍红，失败点是
    `test_agent_manager.py:2817` 的 `wait_for(tick.wait(), timeout=1.0)`——1 秒墙钟预算内后台
    reload worker 还没走到 `arebuild_agent`；该用例只覆盖 update/reload 路径，本轮未触碰
    reload / `_schedule_reload` / `_reload_agent` 任何一行。
  - mypy --strict：首轮报 `invocation.py` 18 条 attr-defined（新 mixin 没继承 `AgentManagerBase`，
    拿不到状态声明）。按其余 mixin 的既有写法改为 `AgentInvocationMixin(AgentManagerBase)` 后
    **Success: no issues found**；MRO 长度仍 26、6 个方法归属不变，行为冒烟复跑通过。
- 剩余：manager.py 529 行余下为 `__init__` + setter 系列 + `boot/shutdown/restore_agents`
  生命周期 + 校验，台账（第二十二轮）已判定继续拆收益递减，保持原地。

### 前端线本轮（两个文件 exhaustive-deps 收口，78 → 65）

- [x] 定位：全仓 78 条 exhaustive-deps 里，`pages/Agent/Memory/VectorSearchConfig.tsx`（7 条）
  与 `pages/Agent/Skills/useSkills.ts`（6 条）全部是 antd `App.useApp()` 返回的
  `message` / `modal` 未进依赖数组。
- [x] 判定可安全补：两者是 antd 内部 `useMemo` 缓存的稳定实例，跨渲染引用不变，
  补进依赖不会改变 `useCallback` / `useEffect` 的执行次数与时序——与第二十四轮「补依赖可能改变
  副作用时序、不机械修复」的顾虑不冲突（该顾虑针对业务态依赖）。
- [x] 逐条补齐：VectorSearchConfig 7 处（初载 effect、保存/应用/停用/删除四个 useCallback、
  下载状态通知 effect）、useSkills 6 处（create/update/toggle/delete/importUrl/importZip，
  其中 delete 与停用一并补 `modal`）。
- 验证：`npx eslint src/pages/Agent/Memory/VectorSearchConfig.tsx
  src/pages/Agent/Skills/useSkills.ts` → **0 warnings**（改前 7 + 6）；`npx tsc -b` → exit 0。
- 剩余：全仓 exhaustive-deps 78 → 65，其余多为业务态依赖（`t`、组件内 state、props 回调），
  需逐条人工判断，不批量处理；两条拍板项未变（Home 微标签、`adminUsers` 残键）。

### 待拍板（沿用第二十五轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（dsh 版本守卫测试红即此项环境漂移）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- `test_reload_agent_does_not_block_event_loop` 的 1 秒墙钟预算在 E 盘是否需要放宽（测试侧改动）。
- 截止时间「2026-11-12 19:30」已过期；若该截止时间仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-08 01:15）：空闲后第二十七轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 20:13（第二十六轮 `VectorSearchConfig.tsx` /
> `useSkills.ts`），后端最后落盘 12-07 21:30（第二十六轮 `invocation.py`），台账 21:31。
> 巡检时无 pytest / tsc / vitest 在途；`vite` dev server（PID 7076）仍在 5173 监听，
> `happyclaw run --port 8088`（PID 28096/28896）在跑，18080 无监听、未擅自拉起。
> 两条线各派一个可独立验证节点；仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮（mypy --strict 全仓基线 + 重构新建 mixin 的类型回归收口）

- [x] 首次跑 ship bar 口径的全仓 `mypy --strict src/happyclaw`（`make typecheck` 同参）：
  基线 **162 errors / 62 files**（945 files checked），原始输出
  `E:\HAPPYclaw\.perf\mypy-r27.txt`。此前各轮只对新文件单跑 mypy，全仓基线从未建立。
- [x] 归因：其中 21 条来自本 OOP 重构**新建**的 4 个 mixin 文件自身（属本次重构的回归，非历史债）：
  - `dsh_thin.py` 6 条：`AgentDshThinMixin` 未继承 `AgentManagerBase` → `_paths` 无声明（attr-defined）、
    `attach_dsh_runtime(self)` arg-type、`_dsh()` 返回 `Any` 带来 3 处 no-any-return。
  - `agent_mcp.py` 10 条：基类 `_mcp()` 声明为 `Any`，14 处转发全部 no-any-return。
  - `dispatch.py` 2 条：`get_thread_model` 未在基类声明。
  - `startup.py` 3 条：`_expert_catalog` 未在基类声明。
- [x] 改动（纯类型契约，函数体与运行期行为零变化）：
  - `manager_base.py`：TYPE_CHECKING 引入 `ConnectorCoordinator` / `DshRuntime` / `ExpertCatalog`；
    `_mcp()` → `ConnectorCoordinator`、`_dsh()` → `DshRuntime`；新增 `_expert_catalog: ExpertCatalog | None`
    属性声明、`get_thread_model()` 与 `_skill_package_store()` 桩（与其余 mixin 跨模块调用的既有写法一致）。
  - `dsh_thin.py`：`class AgentDshThinMixin(AgentManagerBase)`（第二十六轮 `AgentInvocationMixin` 同法），
    `_dsh()` 内用 `cast("AgentManager", self)` 交给 `attach_dsh_runtime`。
- [x] 顺带清掉 agents 包内 7 条既有类型债（清完该包全绿）：
  `connectors.py::server_lock` 返回类型 `Any` → `asyncio.Lock`（顶部补 `import asyncio`，删函数内同名导入）；
  `dsh_runtime.py` / `connectors.py` 两处已成孤儿的 `# type: ignore[attr-defined]`
  （`AgentManager.__init__` 已声明 `self.dsh` / `self.connectors`，mypy 判为 unused-ignore）；
  `harness_config.py` 的 `ask_rule` 是普通 dict 字面量，赋给 `HumanInTheLoopMiddleware.interrupt_on`
  （`dict[str, InterruptOnConfig]`，TypedDict）时用 `cast("InterruptOnConfig", dict(ask_rule))`；
  `plugins/metadata.py` 两处 `int(raw.get(...))` / `float(raw.get(...))` 先判 `None` 再转换（异常回退语义不变）。
- 结果：`infra/agents`（153 files）**mypy 全绿**；全仓 **162 → 135 errors / 62 → 53 files**
  （`E:\HAPPYclaw\.perf\mypy-r27-after.txt`）。前后文件集逐一对比：**无新增报错文件**，9 个文件清零。
- 验证：
  - `mypy src/happyclaw/infra/agents` → **Success: no issues found in 153 source files**；全仓 135 条。
  - `ruff check` / `ruff format --check` 对 6 个触碰文件：`harness_config.py` 仍剩既有 I001（428 行内联导入块）
    与 `ruff format --diff` 显示的 216/434 两处既有格式差异（行号均不在本轮改动范围），其余 5 文件全绿。
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_mcp_tool_cache.py
    tests/unit/test_plugin_manager.py tests/unit/infra/dsh -q` → **317 passed, 1 skipped, 2 failed**（1023s）。
    两条失败均为台账既有环境项：`test_reload_agent_does_not_block_event_loop`（1s 墙钟预算，12-05 已记录）、
    `test_version_mismatch_warns_and_is_reported`（venv harness 1.0.14 vs 基线 1.0.9，12-07 已记录）。
- 剩余：全仓仍有 135 条 mypy 错误，分布在大头 `infra/search/happy`（24）、`api/routers/*` 的
  `ChatTurnBody` vs `DashboardTurnLike` 协议冲突（10）、`control/device_link`（23）、dsh 兼容层（约 25）
  等既有模块，不属本次 OOP 线；若要逐模块清零需另开任务（建议按模块单独派单，避免一次改动铺开 50+ 文件）。

### 前端线本轮（26 轮累积改动的生产构建门）

- [x] 先确认可做项边界（只读）：`dashboard/src/routes/index.tsx` 的 `/admin/users`、`/admin/sso`、
  `/admin/agents`、`/orca/admin/users` 均已 `Navigate` 到 `/chat`；Control 目录中文本地化已清零或仅剩
  数据契约。非拍板可做的单人化/体验项已基本穷尽，剩 65 条 exhaustive-deps（需逐条判断）与两条拍板项。
- [x] 因此本轮改做「可部署性门」：`npx vite build --outDir .tmp/build-r27 --emptyOutDir` →
  **✓ built in 9m20s**，PWA 生成 32 条 precache（4678.50 KiB），0 构建错误。
  产物落在 gitignore 内的 `dashboard/.tmp/build-r27`，**未触碰** `src/happyclaw/dashboard/` 打包产物。
- [x] 唯一告警均为既有项：`entry` 1.8MB / `vendor-antd` 2.2MB / `pptx-renderer` 1.5MB 的 chunk 体积提示，
  以及 browserslist 数据 7 个月未更新；均非本轮引入。
- 验证：`npx eslint .` → **0 errors / 65 warnings**（改前 0 errors / 65 warnings，未变化；
  逐文件分布落盘 `E:\HAPPYclaw\.perf\eslint-r27.json`：DesktopPanel 10、ProviderConfigModal 7、
  Embedding 6、KnowledgeBases 6、RemoteBrowser 4…）。
- 剩余：65 条 exhaustive-deps 需按文件逐个判断（DesktopPanel 10 条最大），不做批量补依赖；
  chunk 体积若要做需先拍板是否接受首屏拆包改动。

### 待拍板（沿用第二十六轮，新增两条）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（dsh 版本守卫测试红即此项环境漂移）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- `test_reload_agent_does_not_block_event_loop` 的 1 秒墙钟预算在 E 盘是否需要放宽（测试侧改动）。
- **新增**：全仓 135 条 mypy 错误是否按模块逐个清零（若要，按模块单独派单）。
- **新增**：前端 65 条 exhaustive-deps 与 1.8MB entry chunk 拆包，哪个优先（都属打磨，需定优先级）。
- 截止时间「2026-11-12 19:30」已过期；若该截止时间仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-08 04:25）：空闲后第二十八轮

> 巡检结论：**两条线均空闲**——前端最后落盘 12-07 20:13（第二十七轮 `VectorSearchConfig` /
> `useSkills`，随后只读构建门 + eslint 基线），后端最后落盘 12-08 00:41（第二十七轮 mypy 收口），
> 台账 12-08 01:12。到本轮巡检两条线分别空闲约 8.2 / 3.7 小时；巡检时无 pytest / tsc / vitest 在途；
> `vite` dev server（PID 7076）仍在 5173 监听，`happyclaw run --port 8088`（PID 28096/28896）在跑，
> 18080 无监听、未擅自拉起。两条线各派一个可独立验证节点；仍保持本地工作区，不提交、不推送、
> 不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。
> 环境：C 盘 9.8GB / E 盘 139.8GB 可用（C 盘偏紧，未跑大体积构建）。

### 后端线本轮（mixin 契约审计固化为守卫测试）

- [x] 新增 `tests/unit/agents/test_manager_mixin_contract.py`（5 条），把第二十六轮用 `.perf` 临时脚本
  做的「mixin 契约只读审计」变成常驻回归门；**本轮未改任何 `src/` 代码**：
  1. `AgentManagerBase` 的每个桩在 MRO 中**恰好有一处实现**（缺失即报，附方法名清单）；
  2. 任何方法名不得由两个类同时提供（防两个 mixin 静默覆盖）；
  3. `manager.py` 行数 ≤ 560（当前 529）——二十余轮拆分的成果不能被整段搬回；
  4. `infra/agents/**` 的 AST 扫描不得出现 `happyclaw.api` / `happyclaw.cli` / `happyclaw.launch`
     导入（AGENTS.md §5 硬禁）；
  5. 自检：基类可见可调用体 ≥ 50、MRO ≥ 20 项——防止内省退化成空集合后断言「空转变绿」。
- 事实基线（只读探针 `E:\HAPPYclaw\.perf\mixinguard-probe.py`）：MRO **26**、基类桩 **60**、无缺失、
  无重复、`manager.py` **529** 行、`infra/agents` 153 个文件 0 处越界导入。
- 验证：`uv run` 等价口径 `.\.venv\Scripts\python.exe -m pytest
  tests/unit/agents/test_manager_mixin_contract.py -q` → **5 passed**（18.0s）；
  `ruff check` / `ruff format --check` 全绿（首轮 SIM114 按提示合并分支，无行为变化）。
- 剩余：全仓 mypy 135 条是否按模块清零仍待拍板；`manager.py` 继续拆分维持第二十二轮
  「收益递减」判定，不再单列轮次。

### 前端线本轮（DesktopPanel 的 10 条 exhaustive-deps 收口）

- [x] `pages/Control/RemoteDesktop/DesktopPanel.tsx` 的 10 条 `react-hooks/exhaustive-deps` 全部是
  `App.useApp()` 返回的 `message` / `modal` 未进依赖数组，与第二十六轮 `VectorSearchConfig` /
  `useSkills` 属同一类（antd 内部 `useMemo` 缓存的稳定实例，补依赖不改变执行次数与时序），逐条补齐：
  `requireStream`、安装完成 effect、`handleUninstall`（message + modal 两条）、`streamCallbacks`、
  `handleResolutionChange`（modal）、`handleConnect`、`handleRefreshStream`、`runShortcut`、
  `cancelInstall`、`handleCopyInstallLog`。
- [x] `useLandscapeFullscreen` 的 `onError` 内联箭头未被 lint 报告（自定义 hook 不参与该规则），
  保持原样，不为此改结构。
- 验证：`npx eslint src/pages/Control/RemoteDesktop/DesktopPanel.tsx` → **0**（改前 10）；
  全仓 `npx eslint .` → **0 errors / 55 warnings**（65 → 55）；`npx tsc -b` exit 0；
  `npx prettier --write` 归一该文件（HEAD 版本同样不通过 `--check`，属既有格式债，处理方式与
  第十三至二十六轮一致），`git diff --shortstat` 该文件 **+15 / −10**，其中 12 行为依赖数组、
  2 行为 `remoteDesktop.subtitle` 长行归一，无逻辑改动。
- 剩余：55 条 exhaustive-deps 分布在 `ProviderConfigModal`(7)、`Embedding`(6)、`KnowledgeBases`(6) 等，
  仍需逐文件判断业务态依赖；两条拍板项未变（Home 微标签、`adminUsers` 残键）。

### 待拍板（沿用第二十七轮）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（dsh 版本守卫测试红即此项环境漂移）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- `test_reload_agent_does_not_block_event_loop` 的 1 秒墙钟预算在 E 盘是否需要放宽（测试侧改动）。
- 全仓 135 条 mypy 错误是否按模块逐个清零（若要，按模块单独派单）。
- 前端 65 → 55 条 exhaustive-deps 与 1.8MB entry chunk 拆包，哪个优先（都属打磨，需定优先级）。
- 截止时间「2026-11-12 19:30」已过期；若该截止时间仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-08 08:05）：第二十九轮（前端由并行会话执掌，仅后端动工）

> 巡检结论：**前端线有并行会话在跑，不重复派活、不打断**——今晨 06:27–07:20 有
> GlassLens（settings/GlassSettingsContext）、`styles/tokens.generated.css`、MainLayout、App.tsx
> 落盘，属液态玻璃主题线（12-07 晚 5 笔 dashboard 提交的延续）；其 dev server（PID 7076，5173）
> 与 `happyclaw run --port 8088`（PID 28096/28896）仍在跑，无 pytest/tsc/vitest 在途。
> 后端线自 12-08 00:41 后零落盘，空闲约 7.5 小时 → 派一个决策材料节点。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮（mypy 135 条清零决策材料 + 基线暴露真 bug 修复）

- [x] 从 `E:\HAPPYclaw\.perf\mypy-r27-after.txt`（12-08 00:49 口径）产出按模块分布、按修复性质
  分类（A 纯注解 30 / B None 收窄 ~82 / C 契约调整 20 / D 三方桩 2）与十单式派单顺序建议，
  落盘 `E:\HAPPYclaw\.perf\mypy-r29-decision-pack.md`。除下述 bug 修复外**零代码改动**，
  仅作「是否按模块逐个清零」的拍板材料。
- [x] 分类中发现 D 类项 `infra/utils/browser_media.py:147` 为**真 bug**：导入名
  `HappyClawSettings` 不存在（包实际导出 `happyclaw_browser.HappyclawSettings`，且
  `happyclaw_browser.settings` 是实例非模块），运行时恒走 `except ImportError` 返回 None →
  `api/routers/browser/harness.py` 的 `BrowserSession.create(settings=None)`，
  agent 截图目录配置此前从未生效（静默降级）。按第十轮「基线暴露真实缺陷，均已修并复验」先例修复：
  改为 `from happyclaw_browser import HappyclawSettings`（1 处导入 + docstring 类名同步）。
- 验证：
  - runtime smoke：`harness_settings_for_screenshots_dir(Path('E:/HAPPYclaw/.perf'))` →
    返回真实 `HappyclawSettings` 实例（修复前为 None）；
  - `pytest tests/unit/browser/test_browser_setup.py -q` → **12 passed, 6 skipped**（19.2s）；
  - `mypy --strict src/happyclaw/infra/utils/browser_media.py` → **Success**（该错误消除，
    全仓基线 135 → **134**）；`ruff check` / `format --check` 全绿。
- 剩余：是否按模块清零（134 条）仍待拍板；决策材料已给出单根因高收益项
  （ChatTurnBody 协议冲突 1 处改消 10 条）。

### 待拍板（沿用第二十八轮，不变）

- fnos/native 品牌改名与已部署包升级迁移策略。
- harness 版本守卫与 parity fixtures（dsh 版本守卫测试红即此项环境漂移）。
- Home 图表 7–10px 微标签是否统一到 12px（`pages/Home/**` 有修改禁令）。
- `adminUsers` 剩余 10 键是否迁到中性命名空间。
- `update_store` / `ollama_download_store` 的 `_tasks` 是否加保留上限。
- T6.4 在线库损坏后自动隔离重建 / T7.2 deepseek-harness 低风险护栏点。
- `test_reload_agent_does_not_block_event_loop` 的 1 秒墙钟预算在 E 盘是否需要放宽（测试侧改动）。
- 全仓 134 条 mypy 错误是否按模块逐个清零（决策材料已备：`E:\HAPPYclaw\.perf\mypy-r29-decision-pack.md`）。
- 前端 55 条 exhaustive-deps 与 1.8MB entry chunk 拆包，哪个优先（都属打磨，需定优先级）。
- 截止时间「2026-11-12 19:30」已过期；若该截止时间仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-09 00:04）：第三十轮（两条线均已空闲，先补上轮回归验收）

> 巡检结论：**两条线都已空闲约 3.5 小时，且上轮改动未登记台账**——最后一次落盘为
> 后端 `infra/server_boot.py`（12-08 20:33:42）与前端 `styles/tokens.generated.css`
> （20:32:54）；`happyclaw run --port 8088`（PID 39040/33548）与 vite dev（PID 31484）
> 仍在跑，无 pytest/tsc/vitest 在途。故本轮不新开大改，先对两条线的未登记改动做回归验收。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 上轮未登记改动（盘点结果）

- 后端：`infra/server.py` 1110 → **431 行**，拆出 `infra/server_boot.py`（756 行，
  `ServerBootMixin`：`_prepare_runtime` / `_boot_runtime` / `stop` / `_setup_logging` 等）
  与 `infra/server_logging.py`（252 行，日志格式化、轮转、压缩、清理）。
  `start` / `start_runtime` / `bind_control_plane` 与各 service property 仍留在
  `server.py`（保持既有测试契约：monkeypatch 打的就是 server 模块）。
- 后端：`api/routers/` 错误文案中文化（channels / skill_packages / skills.hub /
  ollama_models / onnx_models / mbti / memory / update / subagents 等），
  复查已无英文 `detail="..."` 残留。
- 前端：首屏减重——`App.tsx` 只保留轻量 Provider，重型 shell 拆到 `AppShell.tsx` 懒加载；
  `ShellCommandPalette` / `ShortcutSheet` 改为按需加载（快捷键 hook 单独成文件）；
  `vite.config.ts` 增加 `vendor-charts` 分包、PWA 预缓存收窄（去掉 `vendor-antd`，
  上限 3 MiB → 2 MiB，重型异步 chunk 走 `globIgnores`）。

### 本轮动作

- [x] 修 `infra/server.py` 两处 I001 导入排序（ruff `--fix`，只动这两个 import 块）。
- [x] 对上面两条线的未登记改动做定向回归（结果见下）。

### 验证

- `pytest tests/unit/i18n -q` → **96 passed**（含单人化文案守卫、前后端 key 对齐）。
- `pytest tests/unit/test_logging.py -q` → **24 passed**。
- `pytest tests/integration/test_server_lifecycle.py tests/unit/test_selfcheck.py -q` → **15 passed**。
- `pytest tests/unit/agents/test_manager_mixin_contract.py -q` → **5 passed**。
- `pytest tests/unit/cli -q` → **123 passed, 10 skipped**。
- `pytest tests/unit/api tests/unit/agents tests/unit/db -q -n 4` → **1559 passed, 17 skipped,
  2 failed**（失败项见「阻塞与待拍板」，均与本轮改动无关）。
- `mypy --strict src/happyclaw/infra/server.py src/happyclaw/infra/server_boot.py
  src/happyclaw/infra/server_logging.py` → **Success**；`ruff check` 三模块 → **All checks passed**。
- 前端：`npx tsc -b` 通过；`npx eslint`（本轮改动的 9 个文件）**0 问题**；
  `npx vitest run src/components/GlassLens src/styles` → **97 passed**；
  `npx vite build` 成功（7m54s），分包读数：`entry` **238.48 kB**（gzip 83.13 kB）、
  `AppShell` **1,097.35 kB**、`vendor-antd` **2,197.28 kB**、`vendor-charts` **812.91 kB**，
  PWA 预缓存 **32 entries / 2,064.34 KiB**（已不含 vendor-antd）。

### 阻塞与待拍板（新增两条）

- **全量 `tests/unit` 在本机跑不完**：串行跑到 34%（约 1,900 例）零失败后进程挂起，
  实测 25 秒内 CPU 增量为 0、无子进程残留；同时段并发跑着 vitest 全量（工作集 3.5 GB）。
  已停止，改用 `-n 4` 分目录回归（api/agents/db 8 分钟跑完 1559 例）。
  全量口径是否接受「分目录并行回归」需拍板。
- **全量 vitest 在本机不可行**：单跑 11 个文件子集即 345 秒；全量两轮均超过 2 小时仍未结束，
  已停止，只保留定向回归。若要以 `make all` 作为出厂口径，需要先解决本机跑测速度问题。
- `tests/unit/agents/test_laya_runtime.py::test_install_reports_ready_and_keeps_log` 失败：
  根因是测试未注入 `free_bytes`，落到真实磁盘（C: 仅剩 3.4 GB < 4 GB 阈值）被安装前
  磁盘检查拦下，属**环境耦合**而非代码回归；修法是在用例里注入 `free_bytes`（测试侧改动，待拍板）。
- `test_reload_agent_does_not_block_event_loop` 仍是已知的 1 秒墙钟预算在 E 盘超时（沿用旧待拍板项）。

## 巡检派单（2026-12-09 04:05）：第三十一轮（两条线空闲，各安排一项）

> 巡检结论：两条线均空闲——后端最后落盘 `infra/server.py`（12-09 00:11，ruff I001 收尾），
> 前端最后落盘 `GlassLens/engine.ts`（12-08 19:36）。复跑基线：`import happyclaw.infra.server` 通过、
> ruff 三模块全绿、`mypy --strict` 三模块 Success、`test_logging` + `test_server_lifecycle` 30 passed、
> 前端 `npx tsc -b` exit 0。8088 实例与新起的 vite dev 未被重启/终止。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮：T6.2 续（启动期知识库依赖探测）

- 先按台账候选核对 `channels` 路由的 gateway 链：新建只读探针
  `E:\HAPPYclaw\.perf\probe-boot-importtime.py`，隔离 home `.perf/home-t61`、端口 18099 跑一次
  `-X importtime` 启动（health 首次 200 = 9442ms；`post_listen.imports` 8826ms，
  `post_listen` 33.4s since_process）。结果：`happyclaw.api.routers.channels` **self 仅 366ms、cum 366ms**，
  `happyclaw.infra.gateway.gateway` 早已被 `runtime.imports` 导入（cum 164ms）→
  该候选收益远低于 0.5s 阈值，**按 T6.2 硬约束不改**，候选核销。
- 同一份采样里 post-listen 最大单项是 `fastembed` **self 4 538ms**（另 `onnxruntime` 359ms），
  父链落在 `infra.knowledge.jobs` → 定位到
  `infra/knowledge/gate.py::warn_if_local_embedding_deps_missing`：它先调 `get_capability()`，
  而后者无条件 `local_embedding_deps_available()`（真的 `import fastembed`），
  即使知识库功能是关闭的、这条告警根本不会输出。
- 改动（`src/happyclaw/infra/knowledge/gate.py`）：告警函数先用零成本的设置判断
  （`knowledge_bases_enabled` 为假，或 `knowledge_embedding_backend` 不是 `onnx` → 直接返回），
  只有真的要告警时才走 `get_capability()`；探测语义（真的 import 一次）保持不变，
  开启本地 embedding 的实例仍会如实告警。
- 先测后改：新增 `tests/unit/knowledge/test_gate.py::test_skip_path_does_not_import_embedding_runtime`
  （记录探测调用次数，断言关闭态与远程后端下为 0）。
- 验证：
  - `pytest tests/unit/knowledge/test_gate.py -q` → **8 passed**；
  - `pytest tests/unit/knowledge tests/unit/agents/test_onnx_service.py
    tests/unit/api/test_knowledge_bases.py -q` → **167 passed**；
  - `ruff check` / `ruff format --check` 两个改动文件全绿；
  - 同机同 home 前后各一次启动探针：health **9442ms → 7482ms**；
    `importtime` 里 `fastembed` 由 1 条（self 4 538ms）变为 **0 条**，`onnxruntime` 亦为 0，
    证明启动导入图真的少了这条链（不是测量抖动）。
- 剩余：`post_listen.imports` 里仍有 `langsmith.types` 0.9s、`apscheduler` 0.55s、
  `mcp.types` 0.53s 与各 router 自身 0.3–0.5s 的冷读成本，均属功能必需，
  下一轮若要继续压，只能拆分 `/api/agents` 首屏依赖或换打包形态，需先拍板。

### 前端线本轮：T16 剩余风险收口（组件样式里的模糊作用域）

- 新增 `dashboard/src/styles/glass.scope.test.ts`：把「关闭玻璃后不得残留模糊」从
  `glass.css` + `mobile.css` Liquid glass 段扩到**全部** `.less` / `.css`，
  合法写法只有两种——选择器带 `[data-glass="on"]`，或模糊量来自 `--hc-*` 令牌且回退值为
  `0px`/`none`；其余必须登记台账（`PRE_GLASS` 接入玻璃前既有材质、`GLASS_ONLY_COMPONENTS`
  只在玻璃开启时挂载的透镜组件），新增值必须走前两种写法或补台账。
- 首跑即为红，抓出 6 条未登记材质：`AssistantFrame` 20px、`MemorySettings` 10px、
  `chatMessages` 8px/4px、`NodeDetailDrawer` 2px、`Terminal` 1px——逐条确认为接入玻璃前的原有设计，
  登记进 `PRE_GLASS` 后转绿；`GlassLayer` / `GlassLens` 的 12px/14px 兜底登记为仅玻璃开启时挂载。
  即「先红后绿」证明守卫不是空转。
- 覆盖核对：`Sidebar`（三处均 `:global(html[data-glass="on"])`）、`PageShell.agentBar`
  （`var(--hc-surface-bar-filter, none)`）、`CommandPalette` 搜索行（`blur(var(--hc-g-field-blur, 0px))`）、
  聊天发送键（`html[data-glass="on"]` + `--hc-g-send-blur`）全部合规，本轮**未改任何 CSS**。
- 验证：`npx vitest run src/styles/glass.scope.test.ts` → **1 passed**；
  `npx tsc -b` → exit 0；`npx eslint src/styles/glass.scope.test.ts` → exit 0。
- 剩余（不变）：浅色主题下 T18 控件材质与 T15 玻璃背景的**运行时读数**仍需浏览器恢复后补测，
  本轮按「不操作浏览器」未做；既有 `glass.guard.test.ts` 4 条仍绿。

## 巡检派单（2026-12-09 08:05）：第三十二轮（两条线空闲，各安排一项）

> 巡检结论：两条线均空闲——后端最后落盘 `tests/unit/knowledge/test_gate.py`（12-09 04:20），
> 前端最后落盘 `glass.scope.test.ts`（04:25），第三十一轮成果已登记本台账。
> 8088 实例（PID 33548/39040，12-08 20:35 起）与 vite dev（PID 26220/50004）仍在跑，
> 未重启/终止；无 pytest/tsc/vitest 在途。仍保持本地工作区，不提交、不推送、
> 不删除文件、不操作浏览器。截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，
> 仍需确认口径。

### 后端线本轮：T6.4 续（异常退出稳定性演练，隔离实例）

- 新增演练脚本 `E:\HAPPYclaw\.perf\probe-kill-drill-t64.py`，隔离 home
  `.perf\home-t64-kill`、端口 18098，全程不触碰 8088/5173 既有实例。
- 流程：boot → health 200 → 并发读负载 5s → `taskkill /F` 强杀（模拟崩溃/断电，
  非优雅关闭）→ 同 home 重启 → 验证；同窗口完成**两轮**强杀循环。
- 结果：
  - 真冷启 health 14.8s（08:06 首次尝试）；本轮首启 7.2s（home 已初始化）；
    agents 路由 deferred 挂载 20.7s 后 200，默认 agent（id=1）已创建。
  - 第一次强杀后 `-wal/-shm` 残留（WAL 未 checkpoint，符合硬杀预期）；重启
    health 6.9s、agents 挂载 13.5s，agent 快照 ids=[1] 与杀前一致（**数据零丢失**）。
  - `/api/health/selfcheck` 6 项全中文：数据库连接正常、**quick_check 通过（4 KB）**、
    主目录/磁盘正常；备份目录缺失与未配置模型两项如实报红（环境语义正确）。
  - 第二次强杀 + 重启：health 7.3s、agents 挂载 13.3s、ids 一致、selfcheck 同上。
- 结论：连续两次硬杀同一 home，SQLite WAL 自动恢复、quick_check 通过、中文自检
  正常输出、agent 数据完整——T6.4「异常退出可见性」链路成立；自动隔离重建
  （仍待拍板）在此场景下并非必需。
- 结果落盘：`E:\HAPPYclaw\.perf\t64-kill-drill-result.json`、`t64-kill-drill.log`。
- 剩余：T6.4 简报 11 的「备份恢复完整性校验」已由 T5.1 覆盖；自动隔离重建仍待拍板；
  真实断电演练不在本机可执行范围。

### 前端线本轮：exhaustive-deps 风险盘点（决策材料，零代码改动）

- `npx eslint .` 全量采样（JSON 报告 `E:\HAPPYclaw\.perf\eslint-r32-full.json`），
  react-hooks/exhaustive-deps 共 **55 条**（与台账 65→55 口径一致），exit 0（均 warning）。
- 产出拍板材料 `E:\HAPPYclaw\.perf\fe-deps-r32-decision-pack.md`，本轮已读源码定性：
  - **39 条** antd 实例型（`message`×27 / `antMessage`×6 / `modal`×6）为 `App.useApp()`
    稳定引用，缺失无害，补齐零收益；
  - **7 条**为有意省略：`ProviderConfigModal.tsx:679` 的 `provider.*` 6 条 + `setDraftModels`，
    L658 注释明确「仅 open/provider.id 变化时水合，避免后台刷新重置表单」——
    机械补齐会引入**表单重置回归，禁止补**；
  - **2 条**纯函数假阳性：`NodeDetailView.tsx:464` 的 `clock`/`monthDay` 仅闭包
    `timeZone` 且 `timeZone` 已在依赖数组；
  - **1 条**已核实的真实陈旧候选：`ChatInput.tsx:705` 缺 `availableAgents`，
    `mentionedExpertIds(wireText, availableAgents)` 会按旧闭包列表解析 @提及
    （新增专家后不生效直至重渲染），补入 deps 是低风险正确修法；
  - **6 条**待逐条核对：`expertMcpServers` / `expertKnowledgeBaseIds`
    （useChatComposerResources.ts）、`catalog`（MinimalAgentSessionNav）、
    `agent.color`（EditAgentDrawer）、`filename`（DocumentPreviewCore）、
    `backend`（StorageBrowseDrawer）、`t`（MBTITest），预计真实 bug 0–3 条。
- 拍板建议：不做全量清零，改做「真实陈旧风险逐条核对修复」；与 entry chunk 拆包
  不冲突（r30 已拆 AppShell + vendor-charts，entry 238.48 kB），两项都做则先 deps
  （成本更低）。
- 验证：零代码改动——巡检前后 `git status` 文件集合一致（total 117 / FE 13 / BE 79，
  含未跟踪文件），本轮仅新增 `.perf` 下探针与材料。
- 剩余：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（沿用禁令不变）。

## 巡检派单（2026-12-09 16:05）：第三十三轮（两条线空闲 8 小时，各安排一项）

> 巡检结论：两条线均空闲——后端最后落盘 `tasks.md`（12-09 08:16），前端最后落盘
> `glass.scope.test.ts`（04:25）。8088 实例（PID 33548/39040）与 vite dev（PID 26220/50004）
> 仍在跑，未重启/终止。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮：全量单测回归验收（覆盖 31/32 轮改动与整个未提交工作区）

- 动机：第 30 轮全量回归后又叠了 31 轮（gate.py 惰性探测）与 32 轮（T6.4 演练，
  零产品码），且工作区累计 95 modified + 22 untracked（+4419/−3247），需一次健康度基线。
- 结果：`pytest tests/unit -q --tb=line`（单进程）→ **5429 passed, 201 skipped,
  7 failed（51 分 26 秒）**。
- **31/32 轮改动零回归**：knowledge/gate、server 拆分相关批次全绿
  （`tests/unit/knowledge`、`test_logging`、`test_server_lifecycle`、`test_selfcheck` 均通过）。
- 7 failed 逐条定性（**均为已知类，无一新回归**）：
  1. fnos 品牌残留 ×4（`test_fnos_docker_persist` 3 条 + `test_fnos_native_stop` 1 条）：
     脚本仍生成 `octop-start-error.txt`/`free_octop_ports`，测试期望 happyclaw 命名——
     沿用第十轮台账结论，改动牵动已部署飞牛原生包迁移策略，**待拍板不动**。
  2. `test_llm_routing::test_version_mismatch_warns_and_is_reported`：harness 1.0.14 vs
     已验证基线 1.0.9，**待拍板项**（第二十四轮起挂账）。
  3. `test_docker_install::test_probe_tencent_mirror_unreachable`：镜像探测受网络环境影响，
     已知环境项。
  4. `test_laya_runtime::test_install_reports_ready_and_keeps_log`：单跑复现（非时序抖动）。
     根因与第三十轮备份项同类——测试未注入 `free_bytes`，`_install` 的 4GB 磁盘预检
     落到真实磁盘（pytest tmp 在 C:，实测仅 2.7GB < 4GB）→ 走 `laya.error_disk` 失败分支，
     starter 未被调用。属环境耦合，修法（测试侧注入 `free_bytes`）与备份项一并待拍板。
- 附带观察：第三十轮两条已知红（备份磁盘项、`test_reload` 1s 墙钟）本轮**均未复现**
  （`tests/unit/api -k backup` 现为 12 passed），磁盘类环境项随 C: 余量波动，符合预期。
- 结果落盘：全量输出见巡检会话日志；本轮未改任何后端代码（纯验收轮）。

### 前端线本轮：exhaustive-deps 真实陈旧风险逐条核对修复（承接 32 轮拍板建议）

- 范围：只动确认的真实项，不做全量清零。9 条告警全部定性（32 轮 6 条候选 +
  复查新增 `EditAgentDrawer:556` 缺 `message`）：
  - **1 条真实陈旧闭包（已修）**：`ChatInput.tsx` `submitMessage` 依赖数组缺
    `availableAgents`——排队派发路径 `mentionedExpertIds(wireText, availableAgents)`
    按旧闭包列表解析 @提及（新增专家后不生效直至重渲染）。补入 deps；
    `handleReclaimQueued` 原本已含该项，无其他 effect 依赖 submitMessage 身份
    （经 `submitRef` 每渲染赋值），改动无副作用。
  - **2 条有意省略（key 模式）**：`useChatComposerResources.ts:324/430` 的
    `expertMcpServers`/`expertKnowledgeBaseIds`——deps 用的是内容键
    `expertMcpKey`/`expertKbKey`（`join("\0")`，第 94-95 行），内容变化必触发重跑；
    机械补齐对象会让 expert 每次重取（新数组身份）都重跑 effect，可能重置已选知识库。
    **禁止补**，与 32 轮 ProviderConfigModal 先例同类。
  - **2 条假阳性**：`MinimalAgentSessionNav:871` 实际使用的 `catalog.patch` 已在 deps；
    `StorageBrowseDrawer:236` 的 `backend` 仅作守卫（`backendId` 已在 deps，
    backend undefined ⟺ backendId undefined），补齐会在同 id 静默刷新时整树重置。
  - **2 条无害缺失（补齐反有害）**：`DocumentPreviewCore:554` 的 `filename` 仅用于
    失败日志，补齐导致改名即重取整个文件；`MBTITest:151` 的 `t` 仅用于 catch 文案，
    补齐导致语言切换时重拉题目打断作答。
  - **2 条 antd 实例型**：`EditAgentDrawer:556` 缺 `message`、ChatInput 剩余
    `antMessage`×2/`modal`×1（32 轮已归类的 39 条同类，`App.useApp()` 稳定引用）。
- 验证：
  - `npx eslint src/pages/Chat/components/ChatInput.tsx` → exit 0，
    `availableAgents` 告警消除（余 3 条均为 antd 实例型）；
  - `npx vitest run src/pages/Chat/components/ChatInput.composer.test.tsx` → **4 passed**；
  - `npx tsc -b` → exit 0。
- 剩余：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（不变）；
  55 条 deps 存量中的 39 条 antd 实例型与 7 条 ProviderConfigModal 有意省略维持不修。

### 待拍板（沿用，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（本轮全量回归再次暴露 4 红，优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（备份项已不复现，laya 项同修法可一并处理）。

## 巡检派单（2026-12-09 20:20）：第三十四轮（两条线空闲约 4 小时，各安排一项）

> 巡检结论：两条线均空闲——后端最后落盘 `tasks.md`（17:12，第三十三轮收口），
> 源码最后落盘 `infra/knowledge/gate.py`（04:19，第三十一轮）；前端最后落盘
> `pages/Chat/components/ChatInput.tsx`（16:07，第三十三轮 deps 修复）。巡检时无
> pytest / tsc / vitest 在途；`happyclaw run --port 8088`（PID 33548）与 vite dev
> （PID 50004，5173）仍在跑，未重启/终止；18097/18098 空闲、未擅自拉起。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮 A：T6.2 剩余候选核销 + 拆分方法面审计（零产品码）

- **qcc / mcp 候选核销（不改代码）**：`infra/connectors/service.py:13` 模块级
  `from happyclaw.infra.connectors import qcc` 确实会拉起 `mcp`（`qcc.py:9-10`），
  但 `api/app.py:435-481` 的 `deferred_router_specs()` 同批导入 `internal_mcp`
  （`api/routers/internal_mcp.py:13` `from mcp.shared.version import …`，会先执行
  `mcp/__init__` → `mcp.types`）。即使把 qcc 改成函数内延迟导入，deferred 窗口里的
  `mcp.types`（当前 self 525ms）仍会被 internal_mcp 支付，收益为 0，低于 T6.2 的
  0.5s 保留阈值 → **不动代码**，候选核销。
- **gateway / doc_edit 候选复核**：`channels` 链第三十一轮已核销（self 366ms）；
  `infra/utils/doc_edit.py` 的 python-docx 只在 `api/routers/workspace.py:37/76/215`
  的函数内延迟导入，boot 图里已无该链 → 两者均无剩余动作。
- **拆分方法面审计（只读探针 `E:\HAPPYclaw\.perf\probe-mixin-parity.py`）**：
  以 `git show HEAD:src/happyclaw/infra/agents/manager.py` 为基准，比对当前
  `infra/agents/**` 的方法名与语句数。结果：HEAD 的 **92 个方法全部仍有定义**
  （missing=0），**无语句数缩水 >40%** 的方法；24 个同名项均为 `__init__` 或
  “基类桩 + 实现”的预期双份，不是丢实现。结论：二十余轮 mixin 拆分未吞掉方法。

### 后端线本轮 B：T6.4 SQLite 文件级损坏可见性（真 bug 修复）

- **演练先暴露问题**（隔离 home `.perf/home-t64-corrupt`、127.0.0.1:18097，
  脚本 `E:\HAPPYclaw\.perf\probe-corrupt-drill-t64.py`）：首启建库后把
  `happyclaw.db` / `.db-wal` / `.db-shm` 内容整体覆写为垃圾（不删除文件），同 home
  重启 → 进程直接 **exit 1**，stderr 是完整 Python traceback，末行
  `sqlite3.DatabaseError: file is not a database`（`infra/db/pool.py:49` 的
  `PRAGMA journal_mode = WAL`），**没有任何中文提示或恢复指引**。
  说明 T6.4 此前的「损坏可见」只覆盖“库能打开但内容损坏”（quick_check），
  文件头级损坏会在建池阶段裸崩。
- **修复**（不触碰用户数据，不改自动隔离重建这一待拍板项）：
  1. `infra/errors.py`：新增 `ErrorCode.DB_FILE_CORRUPT`（500）与
     `corrupt_database_error(path, detail, locale=DEFAULT_LOCALE)`，走
     `HappyClawError.localized` 取本地化文案，details 携带 `path` / `detail`。
  2. `infra/db/factory.py`：`open_database` 用 try/except 捕获
     `sqlite3.DatabaseError` 并转换为上述错误；文件原样保留。
  3. `cli/commands/run.py`：`_run_uvicorn` 外层捕获 `HappyClawError` →
     `fail_happyclaw`（与 config 损坏的既有路径一致），输出 `error: …` 后 exit 1。
  4. 双语文案：后端 `i18n/{zh,en}.json` 与前端 `locales/{zh,en}.json` 的
     `apiErrors` 同步新增 `DB_FILE_CORRUPT`（含 {{path}}/{{detail}} 占位符）。
- **先测后改**：
  `tests/unit/db/test_db_factory.py::test_corrupt_sqlite_file_raises_localized_error`
  （垃圾文件 → `DB_FILE_CORRUPT`、消息含路径、文件仍在）；
  `tests/unit/cli/test_run_cmd.py::test_run_prints_boot_error_without_traceback`
  （exit 1、有文案、无 Traceback）。
- 验证：
  - `pytest tests/unit/db/test_db_factory.py tests/unit/cli/test_run_cmd.py tests/unit/i18n -q`
    → **120 passed**（6m28s）；
  - `ruff check` 五个改动文件全绿；`ruff format --check` 四个文件已格式化
    （`run.py` 仍有 46 行 x509 长行的既有格式债，不在本轮范围）；
  - `mypy --strict` 三个源文件 → **Success**；
  - 端到端复验（同一损坏 home 重启）stderr 变为：
    `error: 数据库文件 E:\…\happyclaw.db 已损坏或不是有效的 SQLite 数据库（file is not a database）。请先从备份恢复；或将此文件移走后重启以重建空库。原始数据未被删除。`
    exit 1、无 traceback。结果与日志：`E:\HAPPYclaw\.perf\t64-corrupt-drill-result.json`、
    `t64-corrupt-boot-stdio.log`、`t64-corrupt-after-fix.err`。
- 附带观察：全新隔离 home 首次 `health` 200 用时 **46.19s**（含默认 agent 创建，
  与 12-09 08:06 的 14.8s 差异较大，疑为与并行 vitest/浏览器占磁盘有关），
  本项不据此下结论，仅登记。

### 前端线本轮：TrajectoryDrawer 折叠摘要 deps 收口（真实陈旧读风险）

- `pages/Chat/components/TrajectoryDrawer.tsx:127` 的 `ledgerEvents` useMemo 依赖里
  有 `t`，但 `formatCallSummary` / `formatTurnSummary` 是每次渲染新建的普通函数且
  未进依赖。现状下语言切换会因 `t` 变化重算、暂不显示错文案，但两个格式化器
  不参与依赖比较，属于「靠外层依赖恰好兜住」的隐式契约，eslint 亦报
  “missing dependencies”。
- 改法（保持重算时机不变）：两个格式化器改为 `useCallback(..., [t])`，
  `ledgerEvents` 依赖数组补入 `formatCallSummary` / `formatTurnSummary`；
  不再以 `t` 作为间接依赖。折叠/搜索/导出等交互零改动。
- 复核另一条同类告警 `EditAgentDrawer.tsx:418 'agent.color'`：该 load effect
  （330-418 行）内不读 `agent.color`，颜色由表单自身持有（256/315 行是另一处
  useMemo/初始化），若补进依赖会让“抽屉打开期间改色”触发整表单重灌 →
  判定为**有意省略，不修**。
- 验证：
  - `npx eslint src/pages/Chat/components/TrajectoryDrawer.tsx` → **0 problems**
    （改前 1 warning）；
  - `npx tsc -b` → exit 0；
  - `npx vitest run src/pages/Chat/components/TrajectoryDrawer.test.tsx` →
    **9 passed**（314s）。
- 剩余：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（沿用禁令不变）；
  全仓 exhaustive-deps 余量不变（39 条 antd 实例型 / 7 条 ProviderConfigModal 等
  有意省略维持不修）。

### 待拍板（沿用，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后**自动隔离重建**（本轮只补了“文件级损坏的中文可见性”，
  重建仍会改动用户数据，未做）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-10 00:05）：第三十五轮（两条线空闲约 2.8 小时，各安排一项）

> 巡检结论：**两条线均空闲**——后端最后落盘 `infra/db/factory.py` 等（12-09 20:52，
> 第三十四轮 T6.4 修复），前端最后落盘 `TrajectoryDrawer.tsx`（20:59），台账 21:12。
> 巡检时无 pytest / tsc / vitest 在途；8088 实例与 vite dev（5173）仍在跑，未重启/终止。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：第三十四轮引入的误判修复（损坏 vs 打不开）

- 根因：上一轮把**所有** `sqlite3.DatabaseError` 都映射成 `DB_FILE_CORRUPT`，但
  `OperationalError`（权限不足、被占用、磁盘满、路径不可打开）同样是它的子类，
  会被提示成「文件已损坏，请移走后重建空库」——对健康文件是**有害建议**。
- 改动（不触碰用户数据）：
  1. `infra/errors.py`：新增 `ErrorCode.DB_OPEN_FAILED`（500）与
     `database_open_failed_error(path, detail, locale)`。
  2. `infra/db/factory.py`：按 message 标记分类（`file is not a database` /
     `file is encrypted or is not a database` / `database disk image is malformed` /
     `malformed database schema` → 损坏；其余 → 打不开），前者仍走 `DB_FILE_CORRUPT`。
  3. 双语文案：后端 `i18n/{zh,en}.json` 与前端 `locales/{zh,en}.json` 的 `apiErrors`
     同步新增 `DB_OPEN_FAILED`（指向文件存在性/占用/权限/磁盘空间，且声明原始数据未删除）。
- 先测后改：`tests/unit/db/test_db_factory.py::test_unopenable_sqlite_file_is_not_reported_as_corruption`
  （monkeypatch `SqlitePool` 抛 `OperationalError("unable to open database file")` →
  `DB_OPEN_FAILED`，且文案不含「移走」）。
- 验证：
  - `pytest tests/unit/db/test_db_factory.py tests/unit/i18n -q` → **107 passed**（15.5s）；
  - `ruff check` 三文件全绿；`ruff format --check` 需先对 `errors.py` 归一（仅插入行的行尾，
    已 `ruff format` 单文件，未波及他行）；`mypy --strict` 两个源文件 **Success**；
  - 隔离探针 `E:\HAPPYclaw\.perf\probe-dbopen-r35.py`（只碰 `.perf` 隔离目录）：
    垃圾内容库 → `DB_FILE_CORRUPT`；把目录放在 db 路径 → `DB_OPEN_FAILED`
    且文案为「请确认该文件存在、未被其他程序占用…原始数据未被删除」。
- 剩余：T6.4 自动隔离重建、全仓 mypy 134 条仍待拍板。

### 前端线本轮：T18 控件材质的作用域守卫

- 缺口：`glass.guard` / `glass.scope` 只钉住 `backdrop-filter`，而 T18 的层次全部由
  `background` / `box-shadow` 消费 `--hc-track` / `--hc-raise` / `--hc-knob` 完成；
  关闭玻璃时若这些规则不整体失效，控件会残留一层染色，同样违反
  「关玻璃后与接入前一致」的唯一硬契约。
- 新增两条用例到 `styles/glass.scope.test.ts`（未新建文件）：
  1. glass.css 中所有消费上述三个变量的规则，选择器必须带 `[data-glass="on"]`；
  2. 浅色块必须定义 `--hc-track/--hc-raise/--hc-knob`，深色块必须覆写
     `--hc-track` / `--hc-knob`（否则深色下凹槽不可见）。
- 顺带修正扫描器一个真实缺陷：原实现对引号内内容整体跳过，选择器里的
  `[data-glass="on"]` 被剥成 `[data-glass=]`，`GLASS_ON` 永远匹配不上；此前只因
  `mobile.css` 在 `PRE_GLASS` 台账里才没暴露。现改为保留引号内容、仍不让字符串内的
  `{}`/`;` 干扰结构解析。
- 先红后绿：临时在 glass.css 注入 `.probe-bare-control { background: var(--hc-track) }`
  → 用例报 `glass.css:316 选择器「.probe-bare-control」…不在 [data-glass="on"] 作用域内`；
  删除后 `git diff dashboard/src/styles/glass.css` 为空，仓库 CSS 未改。
- 验证：`npx vitest run src/styles/glass.scope.test.ts` → **3 passed**；
  `npx eslint` 与 `npx prettier --check` 该文件全绿；`npx tsc -b` → exit 0。
- 剩余（不变）：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（沿用禁令）。

### 待拍板（沿用第三十四轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零（材料：`E:\HAPPYclaw\.perf\mypy-r29-decision-pack.md`）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-10 04:04）：第三十六轮（两条线空闲约 3.8 小时，各安排一项）

> 巡检结论：**两条线均空闲**——最后落盘为第三十五轮台账（12-10 00:16）、`styles/glass.css`
> （00:13）、`infra/errors.py` 与 `infra/db/factory.py`（00:07）。04:04 巡检时无 pytest / tsc /
> vitest 在途；8088 与 vite 5173 均**已无监听**（`Invoke-WebRequest` 连接被拒），即上一轮台账记录
> 的两个常驻进程在本轮巡检前已自行退出，本轮未重启也未终止任何进程。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：辅助工具装配从 `_build_harness_config` 收成独立方法

- 缺口：`harness_config.py` 的 `_build_harness_config` 同时负责工作区/后端解析、工具装配、
  中间件链、模型与提示词，单方法近 600 行，工具装配段（cron / knowledge / 设备链路 / adb）是
  其中唯一可以零风险先切的四块——每块都是 `if not team_host:` + 独立返回值。
- 改动（行为不变，逐字迁移）：
  1. `AgentHarnessConfigMixin` 新增 `_cron_tool_bundle` / `_knowledge_tool_bundle` /
     `_device_link_tool_bundle` / `_adb_tool_bundle`，四块原注释、异常兜底与日志原样保留。
  2. `_build_harness_config` 里 50 行内联装配改为四行调用，`team_host` 早退分支与改前一致
     （cron 返回 `None`、其余返回空列表）。
  3. `happyclaw.infra.knowledge.tools` 仍在该分支**无条件导入**（团队宿主也导入），
     保住启动期模块图与改前逐字节一致，不让「收方法」顺手改掉惰性导入边界。
- 先验后改的代价确认：本次只做结构迁移，无性能声明。
- 验证：
  - `pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_manager_mixin_contract.py -q`
    → **161 passed, 1 skipped**（8 分 03 秒）；MRO 契约用例同时证明四个新方法没有与既有 mixin 重名。
  - `ruff check` 仅剩 `harness_config.py:439` 的 I001——已用 `git show HEAD:` 的原始文件复现同一条，
    属先前轮次遗留，本轮不动；`ruff format --diff` 残留的两处（216 行调用折行、447 行导入折行）
    同样在 HEAD 版本里存在，本轮新增行不产生格式偏差。
  - `mypy --strict src/happyclaw/infra/agents/harness_config.py` → **Success**。
- 剩余：`_build_harness_config` 中段的中间件链（约 200 行）仍可再拆，但涉及
  `_session_workspace_mw` 缓存写入顺序，需与 T6.5 的隐式状态收口一起评估；T6.4 自动隔离重建与
  全仓 mypy 仍需拍板。

### 前端线本轮：玻璃作用域守卫补第三道网（TSX 内联样式）

- 缺口：`glass.guard` 与 T18 的 `--hc-*` 守卫都只扫 `.css` / `.less`；`backdropFilter` 写在
  TSX 内联样式（`CSSProperties` 对象、emotion `css` 模板）里时两条守卫都看不见，
  关玻璃后照样残留模糊——仍是同一条「关玻璃后与接入前一致」契约的漏口。
- 改动（只改测试文件 `styles/glass.scope.test.ts`，未动产品码）：
  1. 新增 `PRE_GLASS_TSX` 台账：`components/ServiceRestartOverlay.tsx`（重启遮罩 6px）、
     `pages/Chat/Weather/index.tsx`（天气卡预报区 10px），均为接入玻璃前就存在的材质。
  2. 新增用例 1：扫全部 `.tsx`（排除 `*.test.tsx`）的内联 `backdropFilter` / `backdrop-filter`，
     必须走 `var(--hc-…, 0px|none)` 回退、显式 `"none"`，或登记台账。
  3. 新增用例 2：台账条目对应的文件必须**仍存在**内联模糊，避免豁免变陈旧（文件删了模糊还在台账）。
- 先红后绿：临时把 `layouts/Header.tsx` 的 `backdropFilter: "none"` 改成 `blur(4px)` →
  用例报 `src/layouts/Header.tsx:49 内联样式「backdropFilter: "blur(4px)",」既没有 0px/none 回退，
  也不在 PRE_GLASS_TSX 台账里`；改回后 `git diff dashboard/src/layouts/Header.tsx` 为 **0 行**。
- 验证：`npx vitest run src/styles/glass.scope.test.ts` → **5 passed**（首次绿灯 5 passed 后做红探针，
  回退再跑仍 5 passed）；`npx prettier --check` 全绿；`npx eslint` 无输出；`npx tsc -b` → exit 0。
- 剩余（不变）：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（沿用禁令）。

### 待拍板（沿用第三十五轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-10 12:05）：第三十七轮（两条线空闲约 7.5 小时，各安排一项）

> 巡检结论：**两条线均空闲**——第三十六轮两项均已完成并验证（后端台账 04:34，含
> `pytest … -q` 161 passed 与 mypy Success；前端 `glass.scope.test.ts` 04:31 落盘，5 passed）。
> 12:05 巡检时最后落盘距今约 7.5 小时，无 pytest / tsc / vitest 在途；8088 与 vite 5173
> 均无监听（`Test-NetConnection` 连接被拒），未重启也未终止任何进程。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：T6.2 延续——deferred 路由延迟导入第二批（先复测再动手）

- 依据：T6.2 记录的剩余候选（第三十二轮 17:45 台账）：「qcc 的 mcp 模块级导入、gateway 链、
  doc_edit；下一轮先用改后 importtime 重查 agent_mcp / mfa 是否仍被其他 deferred 路径拉起，
  再决定编辑点，继续禁止并发 harness 导入」。
- 步骤（先测基线，无数据不动手）：
  1. 只读复测：用 `-X importtime` 对隔离实例（独立 `HAPPYCLAW_HOME` + 独立端口）做改后
     全启动捕获，确认 agent_mcp / mfa / qcc-mcp / gateway 链 / doc_edit 当前真实是否被
     deferred 路径拉起、各占多少毫秒；把分段数据回填台账。
  2. 只挑数据支撑的 1–2 个编辑点做延迟导入（模块级导入移入实际消费函数，类型注解走
     `TYPE_CHECKING`，业务调用与返回契约不变）；编辑点必须给出改前数字。
  3. 同窗口配对 bench（`bench-startup.ps1` 3 轮中位）：health / agents 任一项改善 < 0.5s
     即回退，不保留；deferred 段（`post_listen.imports`）单独补测一次作方向佐证。
- 验证：改动文件的定向 pytest（参照第三十二轮范围：路由所属单测 + 对应 integration）全绿；
  `ruff check` / `ruff format --check` 改动文件全绿；台账回填改前/改后分段与端到端数字。
- 硬约束不变：不得尝试 catalog 扫描与 harness 导入并发（模块锁死锁，已定论）。

### 前端线本轮：exhaustive-deps 清债第二批（54 条存量定向收口）

- 依据：12:05 巡检实测 `npx eslint .` → **0 errors, 54 warnings**（react-hooks/exhaustive-deps）；
  第二十六轮曾收口两文件 78 → 65，后续轮次降到 54，本批继续。
- 步骤：
  1. 先全量列出 54 条，按文件分组；只挑**修复不改变运行行为**的条目（删除多余依赖、
     补全真实依赖、`useCallback`/`useMemo` 依赖数组修正），目标 10–15 条。
  2. 需要改逻辑才能修的（如依赖补全后引发重复请求/重渲染）一律跳过并在台账写明原因，
     不为消警告引入行为变化。
  3. 每修一批跑一次验证，不憋大招。
- 验证：`npx eslint .` → 0 errors 且 warnings 只减不增；`npx tsc -b` → exit 0；
  改动文件对应的定向 `npx vitest run <相关测试>` 全绿；`npx prettier --check` 改动文件通过。
- 沿用禁令：不操作浏览器；T15/T18 浅色主题运行时读数继续挂起等浏览器恢复。

### 待拍板（沿用第三十六轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 第三十七轮执行结果（2026-12-10 16:04–16:45，两条线均落地）

> 12:05 派单后 4 小时无落盘（16:04 巡检确认：无 pytest / tsc / vitest 在途，8088 / 5173 /
> 18099–18106 均无监听），本轮直接执行第三十七轮两项任务。仍保持本地工作区，不提交、
> 不推送、不删除文件、不操作浏览器。

### 后端线本轮结果：T6.2 第二批复测完成，E1 实施→bench 不达标→回退，零产品码保留

- [x] 只读复测（16:09 冷捕 `E:\HAPPYclaw\.perf\importtime-boot-r37.txt`，home-t61、
  18099，`probe-boot-importtime.py` r37；health 首个 200 = 18119ms）：
  - 结构性结论：`agent_mcp` / `docx` / `doc_edit` / `users.manager` **全捕获零导入**
    （较 r23 进一步：users.manager 的 302ms 残留已消失）；`fastembed` / `onnxruntime` 仍零导入；
    `connectors.qcc` cum 仅 71ms，维持第三十四轮核销；`webauthn` 仅 `db.repos.user_webauthn`
    self 15.4ms，非独立链。r36 的 harness_config 四方法拆分在整 boot 图层面无回归。
  - post-listen 窗口三大头复核：`happyclaw_harness.middleware` cum 21.1s（harness 仓库边界，
    不动）；`threads.artifact` cum 2.47s + `gateway.media.backend_files` self 1.16s——由
    `threads/__init__`、gateway/media 包与 agent_runtime→harness 临界链必然拉起，挪路由导入
    只是把成本移到首回合，无净收益 → 不动；`happyclaw_gateway` cum 1.79s 属核心网关路径 → 不动。
  - **新编辑点 E1**：`psycopg` cum 1.69s，源头为 `experts/published_creation.py:14-17`
    模块级 try-import（12-07 r23 捕获时尚不存在的新模块），唯一导入方 `api/routers/experts.py`
    （deferred 路由）。
- [x] E1 实施与回退：把模块级 try-import 改为 `_db_integrity_errors()` 惰性解析
  （`except _DB_INTEGRITY_ERRORS` 单调用点同步改为函数调用，语义逐字节等价）。
  同窗口配对 bench（新增 `E:\HAPPYclaw\.perf\probe-bench-t62.py`，home-t61，各 3 轮中位）：
  health **4151 → 4076ms**（噪声内）、agents **11653 → 12345ms**（无改善）；
  分段日志交叉验证 `post_listen.imports_critical` 6467 → 7005ms、`chat_ready` 7343 → 7926ms
  （改前后分布完全重叠，纯噪声）。按派单阈值「任一项改善 < 0.5s 即回退」**手工逆向三处编辑**，
  回退后 `git status --porcelain` 与 `git diff --stat` 对该文件均为空（工作区回到基线）。
- 结论：T6.2 维持「本仓库边界内编辑点已穷尽」判定（r23 / r34 / 本轮三方一致）。psycopg 候选
  登记为「编辑点已验证可行，但暖态配对 bench 口径下收益不可分辨（冷捕 1.69s 的主体是冷读，
  暖态 <0.5s 噪声底），回退不保留」；后续若采用冷启动单独口径（冷启动指标单独成表）可重新评估。
  bench 方法学备注：暖态 run 间散布 ±0.5–1.2s，<1s 级收益无法用 3 轮中位分辨，后续派单
  阈值口径应把这一点写进前置条件。
- 产物落盘：importtime-boot-r37.txt、probe-bench-t62.py（新增）、6 轮 bench 数字见本轮记录。

### 前端线本轮结果：exhaustive-deps 清债第二批，54 → 14（0 errors）

- [x] 全量列出 54 条（`E:\HAPPYclaw\.perf\eslint-r37-full.json`）并按文件分组；修复 **40 条**，
  终态 `npx eslint .` → **0 errors / 14 warnings**（`eslint-r37-after2.json`），只减不增。
- 修复三类（前提已核 antd 源码稳定性：`es/message/useMessage.js` wrapAPI 为 `useMemo(…, [])`、
  modal `fns` 依赖稳定的 `getConfirmFunc`——`App.useApp()` 实例生命周期内身份恒定，补入
  deps 不触发任何回调重建，运行行为不变）：
  1. **36 条** antd 实例补入 deps：ACP ×2、WorkspaceDrawer ×3、ChatInput ×3、EditAgentDrawer
     ×1、SubagentManager ×2、KnowledgeBases ×6、Embedding ×6、Environments ×3、
     ProviderConfigModal ×6、RemoteBrowser ×4（13 个文件）。
  2. **2 条**多余依赖删除：`Chat/index.tsx:535` `currentWorkspacePath`（回调未引用，派生值
     workspaceDisplayPath/workspaceLabel 已在 deps）；`:1518` `antMessage`（`@/utils/antdMessage`
     模块级导入，outer scope 非法 deps，删除零行为差）。
  3. **2 条**零行为结构修复：`DesktopUpdatePanel` `result` 按 eslint 建议 `useMemo([status])` 化
     （纯派生，输出不变，仅消除 useCallback 每渲染重建）；`NodeDetailView` `clock`/`monthDay`
     改 `useCallback([timeZone])` 并补入 axisTicks deps（原函数仅闭包 timeZone，已在 deps，
     r33 已定性假阳性，此改法让警告与语义同时成立）。
- 中途自查修正：首轮 eslint 复查暴露 2 处自己补多的条目——ChatInput 788 块原警告只缺 `modal`
  （多补的 `antMessage` 变 unnecessary）、NodeDetailView `timeZone` 在 clock/monthDay 入列后
  变多余——均已清理，终态无新增警告。
- 跳过清单（14 条，逐条原因留痕）：ProviderConfigModal:682 有意省略（表单水合，32 轮先例）；
  useChatComposerResources:324/430 内容键模式（33 轮先例）；MinimalAgentSessionNav:871
  （catalog.patch 已在 deps）；StorageBrowseDrawer:236（backend 仅守卫）；DocumentPreviewCore:554
  （filename 仅失败日志，补齐致改名重取）；MBTITest:151（t 仅 catch 文案）；AiPanel:211（补
  agent 对象会随身份变化重复 getContext）；EditAgentDrawer:418（agent.color 补齐会重取详情重置
  表单）；Solo:229（threadId 刻意切换重读 localStorage）；pluginNav:132（pageVersion 驱动
  导航重建）；ChannelsPanel:163（catalogVersion 刷新触发器）；PdfDocumentPreview:633
  （outlineDestVersion 为 ref 缓存失效触发器）；Solo:261（chat.loadHistory 已在 deps，补整对象
  会随每渲染重建 effect）。
- 验证：`npx tsc -b` → exit 0；13 个改动文件 `npx prettier --check` 全绿（10 个文件随
  `--write` 归一，与 33 轮处理方式一致）；定向 `npx vitest run`（WorkspaceDrawer、
  ChatInput composer/prefill/ActionsRow、DesktopUpdatePanel、SubagentDrawer、
  SubagentCatalogDrawer）→ **7 files / 29 tests 全 passed**。
- 剩余：14 条为已定性跳过（见上）；T15/T18 浅色主题运行时读数继续挂起等浏览器恢复。

### 待拍板（沿用第三十七轮，新增 1 项）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- **新增**：bench 派单阈值口径——暖态散布 ±0.5–1.2s 下 <1s 级收益不可分辨，后续 T6.2 类
  派单要么改用冷捕分段对比、要么把阈值提高到 >2s 或明确放弃暖态 bench 口径。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-10 20:15）：第三十八轮（前端恢复活动不打断，仅后端派单）

> 巡检结论：**后端空闲约 3.5 小时、前端恢复活动**。第三十七轮两项均已完成并验证：
> 后端 T6.2 第二批复测 + E1 实施→bench 不达标→手工逆向回退（台账 16:41 落盘，
> 本次巡检已复核 `published_creation.py` 的 `git diff` 为空，回退干净）；前端
> exhaustive-deps 清债 54 → 14（0 errors），`tsc -b` / prettier / 定向 vitest 全绿。
> 20:15 巡检观测：无 pytest / tsc / vitest 在途；8088 无监听；**vite 5173 于 20:08:01
> 被拉起**（`dashboard` 目录 `vite --host`），判定前端线已恢复活动——本轮**不对前端派活、
> 不打断**，其产出由下一轮巡检核销。另有两个 `node ./server/main.mjs` /
> `server.bundle.cjs` 进程与本项目无关联证据，不属于两条线活动，未重启未终止任何进程。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：`_build_harness_config` 中段中间件链拆分——先评估，可零行为迁移才实施

- 收口动作（先做）：T6.2 台账项（第 112 行）按第三十七轮结论勾掉，行内注明
  「编辑点已穷尽（r23 / r34 / r37 三方一致），psycopg 候选回退不保留，见第三十七轮记录」。
- 依据：第三十六轮剩余项——`harness_config.py` 的 `_build_harness_config` 中段中间件链
  （约 200 行，以实际读码为准）仍可再拆，但涉及 `_session_workspace_mw` 缓存写入顺序，
  需与 T6.5 隐式状态收口结论一起评估（T6.5 审计已完成，结论在台账）。
- 步骤（先只读评估，后决定是否动手）：
  1. 只读评估：定位中段中间件链，逐段梳理构造顺序、`_session_workspace_mw` 缓存写入时机、
     早退分支，以及 T6.5 审计登记的隐式状态依赖；产出「可零行为迁移 / 不可」结论与
     候选拆分点清单，回填台账。
  2. 仅当结论为「可零行为迁移」时实施：参照第三十六轮 `_cron_tool_bundle` 等四方法的做法
     拆成独立 mixin 方法；原注释、异常兜底、日志、构造与缓存写入顺序逐字保留；任何需要
     改变写入顺序或提前/推迟构造的方案一律不做，登记待拍板。
  3. 若结论为「不可零行为迁移」：只落台账评估记录，不改产品码，本轮即收。
- 验证（实施时）：`pytest tests/unit/agents/test_agent_manager.py
  tests/unit/agents/test_manager_mixin_contract.py -q` 全绿（第三十六轮口径 161 passed,
  1 skipped）；`ruff check` / `ruff format --check` 改动文件全绿（遗留 I001 等历史条目
  不动）；`mypy --strict src/happyclaw/infra/agents/harness_config.py` → Success。
- 硬约束沿用：基准先行，无基线数据不给结论；不得并发 harness 导入（T6.2 已定论）；
  行为不变是唯一放行条件，有任何疑点按「不可迁移」处理。

### 待拍板（沿用第三十七轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- harness 版本守卫与 parity fixtures（1.0.14 vs 1.0.9）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- bench 派单阈值口径（暖态散布下 <1s 收益不可分辨，需改冷捕口径、提高阈值或放弃暖态 bench）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-11 04:02）：第三十九轮（两条线均空闲，各安排一项并执行）

> 巡检结论：**两条线均空闲**——后端最后落盘 12-10 22:29（`tests/unit/infra/dsh/test_llm_boot.py`），
> 前端最后落盘 12-10 20:58（`dashboard/src/styles/tokens.generated.css`，源文件最后写入 16:22）。
> 04:02 巡检时 8088（PID 26276）与 vite 5173（PID 25056）仍在监听，但 6 秒 CPU 采样增量为 0，
> 无 pytest / tsc / vitest 在途；第三十八轮派单（后端中段中间件链只读评估）无落盘记录。
> 另核销一段未记账的后端活动：12-10 22:04–22:29 把 `REQUIRED_HARNESS_VERSION` 1.0.9 → 1.0.14
> 并同步 `test_llm_boot.py` 两处断言；本轮实测环境内 `happyclaw-harness` 即 1.0.14，
> `pytest tests/unit/infra/dsh -q` → **135 passed**（123.7s），parity fixtures 不含版本字面量，
> 无须连带修改。
> 仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：`_build_harness_config` 中段中间件链收成独立方法（零行为迁移）

- 评估结论：**可零行为迁移**。中段链（plugin → quota → reasoning → knowledge hint → conversation
  context → browser profile → binary guard → 可选 mcp schema → workspace image → thread artifacts →
  ui offload，随后 session workspace / quick chat / device gate / adb gate / dsh skills）的输入
  全部来自 `self` 状态与五个局部变量，段内无跨段回读；`_session_workspace_mw` 的写入位置夹在
  base 列表之后、quick-chat 之前，抽方法后仍是同一行、同一时机；四个条件分支
  （`workspace_override is None` / `device_tools` / `adb_tools` / dsh 开关）原样保留。
  T6.5 审计关注的是该字典本身（`pool.py::_finalize_session_workspace` 读取），与写入时机无关。
- 改动：新增 `AgentHarnessConfigMixin._agent_middleware_chain(...)`，入参为
  `row / backend / workspace_dir / harness_workspace / ws / plugin_middleware / device_tools /
  adb_tools / workspace_override`；`_build_harness_config` 内原 112 行内联链改为一次调用，
  其余（merged_tools、模型、提示词、acp）未动。
- 逐字节自证：脚本比对 HEAD 与当前文件的链块 → 4567 字节 **identical True**（纯搬移，无改写）。
- 验证：`pytest tests/unit/agents/test_agent_manager.py tests/unit/agents/test_manager_mixin_contract.py -q`
  → **161 passed, 1 skipped**（236.8s，与第三十六轮口径一致；MRO 契约用例同时证明新方法无重名冲突）；
  `mypy --strict …/harness_config.py` → **Success**；`ruff check` 仍为单条 I001（行号随搬移
  439 → 324，已用 HEAD 版本复现同一条，属历史遗留不改）；`ruff format --diff` 三处漂移
  （memory 折行、adb 注释 BOM、ui_offload 折行）与 HEAD 完全同源，无新增。
- 剩余：`_build_harness_config` 余下各段（workspace 解析、插件工具装配、模型/提示词）没有再切
  且不牵动顺序的空间；T6.2「编辑点已穷尽」结论不变；T6.4 自动隔离重建与全仓 mypy 仍需拍板。

### 前端线本轮：累积改动回归门（tsc / eslint / 全量 vitest）

- 背景：`dashboard/` 工作区仍有 23 个修改文件（第三十七轮 exhaustive-deps 清债与更早的主题/玻璃
  改动叠加），需要一次完整回归确认彼此没有踩踏。
- 结果：
  - `npx tsc -b` → exit 0。
  - `npx eslint .` → **0 errors / 14 warnings**，与第三十七轮终态逐条一致（14 条均为已定性跳过项）。
  - `npx vitest run` → **358/360 文件、2061/2063 用例通过**（1505.8s）。两个失败均为
    `Test timed out in 20000ms`，无断言失败：`pages/Agent/Channels/ChannelsPanel.test.tsx` 与
    `pages/Chat/components/TrajectoryInspector.test.tsx`。两者单独复跑均全绿
    （前者与 `a11y.guard` / `glass.scope` 合并跑 3 文件 28 用例 passed，61.2s；后者 1 文件 10 用例
    passed，24.1s），且全量运行 setup 累计 17076s、环境 3135s，属 19 路并行下的环境性超时，
    不是本次改动引入的逻辑回归。
- 结论：23 个累积改动文件在 tsc / eslint / 全量 vitest 三道门下无真实红项；超时项保留记录，
  后续全量门建议单独抬 `testTimeout` 或分片跑，不复用 20s 默认值。
- 剩余：T15/T18 浅色主题运行时读数仍需浏览器恢复后补测（禁令不变）。

### 待拍板（第三十九轮）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。
- 已核销（移出）：harness 版本守卫与 parity fixtures——环境实测 1.0.14，DSH 单测 135 passed。

## 巡检派单（2026-12-11 08:02）：第四十轮（两条线均空闲约 3.2 小时，各安排一项并执行）

> 巡检结论：**两条线均空闲**——后端最后落盘 12-11 04:47（第三十九轮台账写入），
> 前端源码最后落盘 12-10 16:22。08:02 巡检时 8088（PID 484/26276）与 vite 5173
> （PID 25056）仍在监听，但无 pytest / tsc / vitest / mypy / ruff 在途；第三十九轮两项
> 均已核销（后端中段中间件链拆分 161 passed + mypy Success；前端全量回归门 2061/2063，
> 2 个环境性超时单跑全绿）。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 后端线本轮：T6.2 台账收口 + cron/manager.py 只读评估（零产品码改动）

- [x] T6.2 收口（第三十八轮布置、第三十九轮未执行的欠账）：第 112 行按第三十七轮结论勾掉，
  行内注明「编辑点已穷尽（r23 / r34 / r37 三方一致），psycopg 候选回退不保留」。至此
  性能线在仓库边界内的决策自由项全部关闭；剩余 T6.4 / 全仓 mypy / bench 口径 / fnos
  品牌改名 / free_bytes 注入均属待拍板。
- [x] cron/manager.py 只读评估（920 行 / 41KB，单类约 40 方法；全仓最大模块已收敛到
  41–43KB 档）：
  - 候选簇：mail 事件簇（L818–934，约 117 行）；执行簇（L458–810，约 350 行）。
  - 依赖核验：mail 簇交叉引用执行簇（`_execute_claimed`）与调度核心（`_schedule` /
    `_lock` / `_mail_watch`），mixin 化技术上可行（有 agents/manager.py MRO 契约测试
    先例），但拆出后主类仍剩约 800 行。
  - 结论：**不实施**。巨型模块问题已收敛（最大 43KB），按「不做边际收益极低的细节
    打磨」口径本轮不改产品码；若未来大改触碰该文件再议。
- 本轮后端唯一落盘是台账本身（T6.2 勾选 + 本记录），无产品码改动。

### 前端线本轮：全量门超时治理（testTimeout 20s → 45s + 文件级查询窗口收口）

- 改动 1：`dashboard/vitest.config.ts` `testTimeout: 20000 → 45000`，注释补证据
  （19 路并行全量门 setup 累计 14834–17076s，两文件环境性超时、单跑全绿；真挂死仍在
  45s 内失败）。
- 改动 2（本轮全量门新发现）：`ChannelsPanel.test.tsx` 文件顶部
  `configure({ asyncUtilTimeout: 15000 })`——本轮全量门唯一失败是该文件 `findByRole`
  走默认 1s 查询窗口在满载下找不到元素（失败模式已从「20s 用例超时」变为「1s 查询
  窗口」；TrajectoryInspector 本轮已通过，证明 testTimeout 抬升有效）。vitest 每文件
  独立模块注册表，该配置不外溢；文件内 waitFor 均为正向等待，无变慢风险。
- 验证：
  - 定向：ChannelsPanel + TrajectoryInspector + glass.scope + tokens.guard →
    **4 files / 32 tests passed**（106.3s）。
  - 全量（08:08–08:30，1314.8s）：**359/360 文件、2062/2063 用例通过**，唯一失败即
    上述 ChannelsPanel 查询窗口 flake，单跑 10/10 全绿（62.9s）；收口后该文件复跑
    10/10 全绿（66.9s），`prettier --write` / `eslint` / `tsc -b` 全部 exit 0。
  - 配置文件：`tsc -b` / `eslint vitest.config.ts` exit 0。
- 结论：两类满载超时机制均已收口；全量门满载完全转绿（预期 2063/2063）待下一次
  全量运行确认。
- 剩余：T15/T18 浅色主题运行时读数仍等浏览器恢复（禁令不变）。

### 待拍板（沿用第三十九轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入（laya 项）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-11 12:05）：第四十一轮（两条线均空闲，各安排一项验证并串行执行）

> 巡检结论：**两条线均空闲**——后端最后落盘 12-11 04:47（第三十九轮台账），源码最后落盘
> 12-11 04:06（`infra/agents/harness_config.py`）；前端最后落盘 12-11 08:33
> （`pages/Agent/Channels/ChannelsPanel.test.tsx`），台账 08:37。12:05 巡检时无
> pytest / tsc / vitest 在途；8088 实例（PID 484/26276）与 vite dev（5173）仍在监听
> 但空闲，未重启/终止。两条线各派一项验证；为避免并行重负载互相造成环境性超时
> （第三十四轮已有并行 vitest 导致首启计时异常的先例），本**串行执行**：先前端
> 全量门，完成后再接后端全量单测。仍保持本地工作区，不提交、不推送、不删除文件、
> 不操作浏览器。截止时间「2026-11-12 19:30」已过期，本轮继续按巡检执行，仍需确认口径。

### 前端线本轮：全量门满载转绿确认（核销第四十轮遗留收尾项）

- 背景：第四十轮治理后台账明确挂账「全量门满载完全转绿（预期 2063/2063）待下一次
  全量运行确认」。
- 执行：`dashboard/` 下 `npx vitest run`（19 路并行，与 r39/r40 同口径）。
- 结果：**360/360 文件、2063/2063 用例全部通过**（1150.9s；setup 13817.4s /
  environment 2007.2s / tests 448.7s），exit 0，无任何失败、无超时。
- 结论：第四十轮两项治理（`vitest.config.ts` testTimeout 20s→45s、
  `ChannelsPanel.test.tsx` 顶部 `configure({ asyncUtilTimeout: 15000 })` 查询窗口收口）
  经满载验证完全生效，满载门正式转绿，该收尾项闭环。

### 后端线本轮：全量单测回归验收（覆盖 r34–r40 累积改动，与 r33 同口径）

- 动机：r33 全量回归（12-09，覆盖 31/32 轮）后，r34（T6.4 文件级损坏修复：触
  `infra/errors.py` / `infra/db/factory.py` / `cli/commands/run.py` / 后端+前端
  `i18n` 共 6 个文件）与 r39（`harness_config.py` 中段中间件链抽独立方法 +
  `REQUIRED_HARNESS_VERSION` 1.0.9→1.0.14 及 `test_llm_boot.py` 断言同步）均有
  真实代码改动，但只做过定向验证，需一次全量健康门与 r33 基线逐条对比。
- 执行：`.venv\Scripts\python.exe -m pytest tests/unit -q --tb=line`（单进程，与 r33 同口径）。
- 结果：**1 failed, 5438 passed, 201 skipped**（1997.8s / 33:17）。
- **唯一失败定性：非新回归，等同 r33 挂账项第 4 条**：
  - 失败：`tests/unit/agents/test_laya_runtime.py::test_install_reports_ready_and_keeps_log`
    （L120 `assert started is True`）。
  - 单跑复现 5.24s（非时序抖动）：`started` 为 False，`starter()` 从未被调用。
  - 根因逐字节等同 r33：测试构造 `LayaRuntime` 时**未注入 `free_bytes`**
    （`test_laya_runtime.py:110-118`），走默认 `_default_free_bytes` →
    `shutil.disk_usage(root)` 读真实 tmp 所在磁盘；本轮实测 **C: 盘余量仅 1.56GB**
    < `_MIN_FREE_BYTES = 4GB`（`laya_runtime.py:34`）→ `_install`
    （`laya_runtime.py:352-360`）走 `laya.error_disk` 失败分支提前 return，不调用
    starter。修法（测试侧注入 `free_bytes`）与备份项一并待拍板。
- **与 r33 基线对比**（r33：5429 passed / 201 skipped / 7 failed）：
  - `test_llm_routing::test_version_mismatch_warns_and_is_reported`：r39 已对齐
    harness 版本（1.0.9→1.0.14）并同步断言，本轮**已核销**（不红）。
  - `fnos` 品牌残留 ×4 + `test_docker_install::test_probe_tencent_mirror_unreachable`
    共 5 条：r33 已注为环境波动项（网络 / 磁盘），本轮未复现（C: 余量 1.56GB 也印证
    磁盘类项随余量波动），属环境变化，非被修复。
  - 本轮通过数 5438 vs r33 的 5429：差值 9 为 r34 新增 `DB_FILE_CORRUPT` 本地化错误
    的测试（`test_db_factory.py` / `test_run_cmd.py`）与版本对齐相关断言，符合预期。
- 结论：r34（T6.4 文件级损坏可见性修复）、r39（harness_config 中段链零行为拆分 +
  harness 版本对齐）的真实代码改动**零回归**；全量门唯一红项为已知环境耦合待拍板项。

### 待拍板（沿用，无新增；free_bytes 项本轮补齐根因证据）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入（laya + 备份项）——**本轮根因已坐实**：测试未注入探针，
  默认读真实磁盘；当前 C: 余量 1.56GB < 4GB 阈值稳定复现，修法为测试侧 monkeypatch
  `free_bytes` 注入 ≥4GB，不影响产品码。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 134 条是否按模块逐个清零。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-12 04:20）：第四十二轮（两条线均空闲；本轮只做回归核查，不新增产品码）

> 巡检结论：**两条线均空闲**，最近写入来自并行的插件融合线——前端 12-12 01:46（locales）/
> 01:03（`PluginBackendSelect.tsx`），后端 12-12 02:16（`plugins/dsh_catalog.py`、
> `plugins/plugin_build.py`、`api/routers/plugins.py`）；单人化线本身最后落盘 12-11 13:05（台账）。
> 04:02–04:20 巡检：无 pytest / tsc / vitest / mypy / ruff 在途；5173、8088、18080、8098 均无监听；
> 存活 node/python 进程经命令行核对分别为 WorkBuddy、Tabbit 运行时与无关静态服务器（8787），
> 未重启、未终止。两条线核心任务已全部转为「待拍板」，本轮不重复派活、不新增产品码改动，
> 只做回归核查给决策提供依据。仍保持本地工作区，不提交、不推送、不删除文件、不操作浏览器。
> 截止时间「2026-11-12 19:30」已过期，仍需确认口径。

### 前端线本轮：累积改动回归门复核（只读）

- `npx tsc -b` → exit 0。
- `npx eslint .` → **0 errors / 14 warnings**，与第三十七/三十九轮终态逐条一致（无新增）。
- 定向 `npx vitest run` 6 文件 → **53 passed**（186.7s）：`PluginBackendSelect.test.tsx`、
  `styles/glass.scope.test.ts`、`plugins/dshCompat/loaderShim.test.tsx`、`a11y.guard.test.ts`、
  `ChatInputActionsRow.test.tsx`、`ChannelsPanel.test.tsx`。
- 结论：dashboard 工作区 13 个修改文件 + 4 个新增文件（玻璃、插件后端选择器、通道测试、
  vitest 配置）与历史改动无踩踏；前端线剩余仅 T15/T18 浅色主题运行时读数（受「不操作浏览器」
  禁令挂起）与 14 条已定性跳过的 exhaustive-deps。

### 后端线本轮：mypy 全仓清点 + 已知红用例复核（只读，零产品码改动）

- `mypy --strict src/happyclaw` → **144 条**（台账 r33/r37 记 134；增量 10 条全部落在插件融合
  新文件：`api/routers/plugins.py` 10、`plugins/dsh_catalog.py` 2、`backend_scope.py` 1，
  单人化/OOP 主线文件零新增）。
- 分布（Top）：`infra/search/happy/engines.py` 14、`control/device_link/agent_tools.py` 13、
  `api/routers/plugins.py` 10、`search/happy/ranker.py` 10、`device_link/today/items.py` 8、
  `dsh/llm/langchain_model.py` 5、`utils/google_discovery.py` 5；错误码 union-attr 43 /
  arg-type 35 / no-any-return 13 / assignment 11 / no-untyped-def 9。
- 已知红用例复核：`pytest tests/unit/agents/test_laya_runtime.py -q` → **10 passed**（3.54s）。
  当前 C: 余量 5.96GB > `_MIN_FREE_BYTES` 4GB，印证 r41「环境耦合、非代码回归」定性；
  C: 余量回落到 4GB 以下时会再次复现，测试侧 `free_bytes` 注入仍待拍板。
- 结论：全仓 mypy 清零需按模块分批（建议先 `api/routers/plugins` + `search/happy`，两者
  34 条占 23.6%），属口径决策，不在未拍板前动手。

### 待拍板（沿用第四十一轮，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入（laya + 备份项）——r42 复核：C: 余量回升后用例自愈，
  但余量 <4GB 的机器仍会红。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 144 条是否按模块逐个清零（r42 已给出分布与建议起点）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-12 08:05）：第四十三轮（两条线空闲 → 后端线派一轮可独立验证的收口）

> 巡检：08:03 复核，代码侧最后落盘仍是插件融合线 12-12 02:16（后端）/ 01:46（前端）；
> 无 pytest / tsc / vitest / mypy / ruff 在途；存活的 node/python 进程经命令行核对为
> WorkBuddy、Tabbit 运行时与无关静态服务器（8787），未重启、未终止。
> 两条线均已空闲约 6 小时，按「空闲即派下一轮」规则给后端线派两项：一条测试环境耦合修复，
> 一条 mypy 批次收口。仍保持本地工作区：不提交、不推送、不删除文件、不操作浏览器。

### R43-A 消除 laya 安装用例的真实磁盘耦合（仅测试侧，零产品码）

- 根因沿用 r42 结论：`test_install_reports_ready_and_keeps_log` 未注入 `free_bytes`，
  默认 `_default_free_bytes` 读真实磁盘，C: 余量 < 4GB 时被 `laya.error_disk` 拦下、
  starter 未被调用。
- 改动：该用例注入 `free_bytes=lambda: 8 * 1024**3`（4 GB 阈值之上），与其他三条失败分支
  （端口占用 / 缺 Python / 磁盘不足）的既有断言不变。
- 验证 1：`pytest tests/unit/agents/test_laya_runtime.py -q` → **10 passed**。
- 验证 2（反向证明）：把 `shutil.disk_usage` monkeypatch 成抛 `AssertionError` 后重跑
  → **10 passed**，说明该文件已完全不依赖真实磁盘余量。

### R43-B 插件融合新增文件 mypy --strict 清零（13 → 0，行为不变）

- `infra/agents/plugins/backend_scope.py`：`_read()` 直接返回 `settings_repo.get()` 的 Any，
  改为 `isinstance(value, str)` 收窄，非 str 仍返回 None，与 `str | None` 契约一致。
- `infra/agents/plugins/dsh_catalog.py`：安装 / 升级两处 `_dsh_progress_finish(error_code=…)`
  的 `Any | str | Literal[True] | None` 显式转 str（空值仍为 None）。
- `api/routers/plugins.py`：`/dsh/runtime` 两处返回值加 `cast`；`_dsh_rows` 的 runtime 变量
  显式注解 `dict[str, Any]`（两处）；`_invoke_timeout` 先判 None 再 `float()`（None 仍回落默认值）。
- 验证：`mypy --strict` 三文件 → Success；全仓 `mypy --strict src/happyclaw` → **144 → 131**
  （无新增，其余分布不变）。
- 验证：`pytest tests/unit/plugins tests/unit/dsh_compat tests/unit/api/test_plugins_backend.py
  tests/unit/agents/test_laya_runtime.py -q` → **222 passed**。
- `ruff check` 四文件通过。`ruff format --check` 在 `api/routers/plugins.py`（HEAD 版本即已
  失败）与 `infra/agents/plugins/dsh_catalog.py` 的 `_dsh_build_plugin` 段报 would-reformat：
  均为插件融合线未提交代码的既有格式漂移（混合行尾 / 空行），非本轮引入；为避免踩踏并行
  工作线，本轮不做整体重排。

### R43-C 全量单测回归 + 1 条过期用例修复

- `pytest tests/unit -q` 全量：**5469 passed / 201 skipped / 6 failed**（3664s，1:01:04）。
- 已修：`tests/unit/agents/test_hitl_session_policy.py::test_resume_hitl_binds_thread_scope`
  手工 `AgentManager.__new__` 组装后未提供 `resume_hitl` 新增的协作方（池化 dispatch id、
  存活校验、模型标签、会话工作区收尾），报 `'AgentManager' object has no attribute '_repos'`。
  修法为用例内把这四处协作方替换为桩（本用例只验证 HITL 线程作用域绑定），
  重跑 `pytest tests/unit/agents/test_hitl_session_policy.py -q` → **13 passed**。
- 未修（根因已定，属插件融合线语义变更，需该线更新用例）：以下 5 条失败均为
  「仅设 `HAPPYCLAW_DSH_*` 环境变量即期望挂载 DSH 工具」，而 `_build_harness_config`
  现在先按插件后端模式裁剪装配（`harness_config.py:474-478`，默认 octop 模式不含 DSH），
  环境变量已不再是唯一开关。修法是让用例把插件后端写为 `fusion`/`dsh` 再断言：
  `test_tools_switch.py` 4 条（no provider / with provider / exec bundle / workspace 不可解析）
  与 `test_dsh_agent_prompt.py::test_out_of_root_skill_is_rejected_not_silently_skipped`
  （技能注入同样受该模式裁剪）。

### 待拍板（沿用 r42，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入——laya 项 r43 已修；备份项仍为「测试读真实磁盘」同源问题。
- 插件融合线需更新 5 条 DSH 用例以匹配「按插件后端模式裁剪装配」的新语义
  （见 R43-C，属该线未完成工作，本轮只记录不动手）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 131 条是否按模块继续清零（r42 建议起点 `search/happy` 26 条、
  `control/device_link` 21 条，均需改解析/收窄逻辑，非纯注解）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 截止时间「2026-11-12 19:30」已过期；若仍有效，本线应停止派单，请确认口径。

## 巡检派单（2026-12-12 16:05）：第四十四轮（两条线空闲；后端线收口 r43 遗留的 5 条红用例）

> 巡检结论：**两条线均空闲**——后端源码最后落盘 12-12 08:12（插件融合线
> `plugins/dsh_catalog.py`），前端最后落盘 12-12 11:51（`styles/tokens.generated.css`
> 被生成器改写为同内容，`git status` 无差异；真实源码最后改动 12-12 01:46 locales）。
> 16:02 巡检：无 pytest / tsc / vitest / mypy / ruff 在途；5173 / 8088 / 18080 / 8098
> 均无监听（8000 为无关的 Manager.exe）。未重启、未终止任何进程。
> r43 已把插件融合线文件 mypy 清到 0（全仓 144→131）并修好 laya 用例，但全量单测
> 仍留 5 条红；插件融合线此后未再动过这两个测试文件（最后修改 11-26），故本轮由后端线
> 收口这 5 条。仍保持本地工作区：不提交、不推送、不删除文件、不操作浏览器。

### R44-A 5 条 DSH 用例对齐「按插件后端模式裁剪」语义（仅测试侧，零产品码）

- 根因（沿用 r43 定性，本轮逐条复核）：`harness_config.py:474-478` 先解析
  `plugins.backend.*`（默认 `octop`），只有 `dsh` / `fusion` 才 `include_dsh=True`；
  5 条用例只设 `HAPPYCLAW_DSH_*` 环境变量、未固定后端模式，因此工具/提示段根本不会
  装配，断言自然拿不到 `dsh__*` 与跳过原因。该语义与 `specs/plugin-fusion/spec.md`
  §3「模式裁剪表」及既有 `test_fusion_filter.py` 一致，属用例过期而非产品回归。
- 改动（2 个文件、12 行）：
  - `test_tools_switch.py`：4 条用例的 `_build_harness_config(...)` 显式传
    `plugin_backend="dsh"`（含各自 baseline，保证对比基准同模式）；
    `test_switch_on_without_provider...` 顶部补充模式说明注释。
  - `test_dsh_agent_prompt.py`：`test_out_of_root_skill_is_rejected_not_silently_skipped`
    两次构建（告警分支 + strict 抛错分支）同样固定 `plugin_backend="dsh"`。
  - 未改任何断言、未改产品码、未放宽 `SKIP_*` 期望。
- 验证：
  - 定向：两文件 `pytest -q` → **11 passed**（44.2s；修前 5 failed / 6 passed）。
  - 相邻面：`pytest tests/unit/infra/dsh tests/unit/dsh_compat tests/unit/plugins -q`
    → **342 passed**（169.5s）。
  - `ruff check` 两文件：无新增，仅 `test_tools_switch.py` 既有 `I001`
    （导入块在 HEAD 即如此，本轮未触碰 import，按「不顺手清理」保留）。
  - `ruff format --check`：`test_dsh_agent_prompt.py` already formatted；
    `test_tools_switch.py` 剩余 would-reformat 均为 HEAD 既有的换行/行尾偏差
    （L75-77、L223-225 及末尾空行），本轮新增行已按 100 列单行写法与格式器一致。
- 剩余：后端线可自主项已清零；以下均为口径决策。

### 前端线本轮：不派新活（避免重复与边际收益为零）

- r42 已对 dashboard 全部未提交改动做过 `tsc -b`（exit 0）、`eslint .`（0 error /
  14 warning，逐条有定性）、6 文件定向 vitest（53 passed）；12-12 11:51 的
  `tokens.generated.css` 为同内容重写，工作区无新差异。
- 因此本轮无新增可验证节点：T15/T18 浅色主题运行时读数受「不操作浏览器」禁令挂起，
  14 条 `exhaustive-deps` 已定性跳过。重跑全量 vitest 只会复现 r41 同样的 2063/2063，
  不产生新证据，故不派单。

### 待拍板（沿用 r43，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- 测试侧 `free_bytes` 注入：laya 项 r43 已修；备份项同源问题仍待处置。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 131 条是否按模块继续清零（r42 已给分布；r43 已清插件融合 13 条）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令才能补测。
- 截止时间「2026-11-12 19:30」早于当前日期（2026-12-12），本轮按用户最新指令继续
  巡检执行；若该截止时间仍具约束力，本线应停止派单，请确认口径。

## 巡检派单（2026-12-13 20:00）：第四十五轮（两条线空闲超 1 天；仓库迁移后环境恢复 + 后端 mypy 两批收口）

> 巡检结论：**两条线均空闲**。代码侧最后落盘仍为 12-12（后端插件融合 08:12、前端
> 11:51 tokens 同内容重写），单人化/OOP 线最后落盘 12-12 13 时档台账。本次巡检同时
> 发现**仓库路径已变更**：原 `E:\HAPPYclaw\Octop` 只剩空的 `desktop/src/.dev-runtime` 残留，
> 实际工作树迁至 `E:\HAPPYclaw\projects\Octop`（git 目录与全仓目录 mtime 为 12-13
> 19:28–19:48），新 `.venv` 于 19:36–19:42 重建；旧 `.venv` 的 editable 安装仍指向已不存在
> 的旧路径，导致 `import happyclaw` 直接失败。20:00 巡检：无 pytest / tsc / vitest / mypy /
> ruff 在途，8088、5173、18080 无监听；`node ./server/main.mjs`、`server.bundle.cjs`、
> npx MCP server 进程与本项目无关，未重启未终止。仍保持本地工作区：不提交、不推送、
> 不删除文件、不操作浏览器。

### 环境恢复（先行，否则两条线无法验证）

- `uv pip install -e . --no-deps`（`UV_CACHE_DIR=E:\HAPPYclaw\projects\Octop\.uv-cache`）
  → 安装项由 `file:///E:/HAPPYclaw/Octop` 改指 `file:///E:/HAPPYclaw/projects/Octop`；
  `python -c "import happyclaw"` 恢复正常。
- 已知坑：新 `.venv\Scripts` 下的 `uv` 生成式 trampoline（`mypy.exe` / `pytest.exe`）在本机
  报 `uv trampoline failed to canonicalize script path`，统一改用
  `uv run --no-sync python -m mypy|pytest|ruff` 调用，不修改 venv 内容。

### 后端线本轮：mypy --strict 两批收口（131 → 95，纯类型改动，零行为变化）

- 基线（本轮实测，与 r44 记录一致）：`mypy --strict src/happyclaw` → **131 errors / 50 files**。
- 批次一（10 条 → 0）：`infra/utils/google_discovery.py` 5 条、`infra/dsh/llm/langchain_model.py` 5 条。
  - google_discovery：`build_with_fallback` 补 `-> Any`；`module.build = …` 改
    `module.__dict__["build"] = …`（同时满足 mypy `attr-defined` 与 ruff B010）；
    `create_module(spec: ModuleSpec) -> ModuleType | None`、
    `find_spec(fullname, path: Sequence[str] | None, target: ModuleType | None) -> ModuleSpec | None`
    补全签名，内部 `spec` 显式注解为 `ModuleSpec | None`。
  - langchain_model：`_tool_schema` 的 `function` 取值改 `cast("Mapping[str, Any]", …)`，
    非 Mapping 取值仍原样透传（运行语义不变）；`ToolCallDelta` 的 `entry` 标注为
    `ToolCallChunk`；`UsageChunk` 的 `usage_metadata` 用 `cast("UsageMetadata", …)`。
- 批次二（26 条 → 0，4 文件）：`infra/search/happy/` 的 `engines.py`、`ranker.py`、`search.py`、`config.py`。
  - `engines.py`：bs4 标签属性统一 `cast("str", …)`（`href` / `data-mdurl`），`Tag | None`
    的 `get_text` 用 `cast("Tag", …)`，`topics` 补 `list[dict[str, Any]]`；行为逐行等价，
    非 str 属性仍按原路径抛出。
  - `ranker.py`：`rank()` 返回与内部容器补 `dict[str, Any]`；`_sort_ts` 的 `_parse_dt`
    由「调用两次」改为「调用一次 + `is not None` 判定」（纯函数，输出不变）；
    循环变量重命名消除 `no-redef`（`item` → `raw` / `entry_item` / `row`）。
  - `search.py`：`_fuse` 循环变量同样重命名；`config.py`：`snapshot() -> dict[str, Any]`。
- 验证：
  - `mypy --strict` 两批涉及文件 → **Success**；全仓 → **95 errors / 44 files**（131 → 95，
    无新增错误；剩余最大头仍为 `control/device_link` 21 条，属 r42 口径的下一批次目标）。
  - `pytest tests/unit/infra/search -q` → **21 passed**；`pytest tests/unit/infra/dsh -q`
    → **135 passed**；`pytest tests/unit/test_selfcheck.py -q` → **9 passed**。
  - `ruff check` 六个改动文件：新增行为 0 条。既有 `UP017`（`timezone.utc`）、`UP041`
    （`asyncio.TimeoutError`）与 `status.py` 的 format 漂移在 HEAD 版本逐条同样存在
    （已用 `git show HEAD:…` 副本 + `--config pyproject.toml` 对照），按「不顺手清理」保留；
    `langchain_model.py` 的 format 漂移同为 DSH 线未提交代码既有问题，本轮新增行已对齐。

### 前端线本轮：迁移后回归门复核（只读，无新增可验证节点）

- `npx tsc -b` → exit 0。
- `npx eslint .` → **0 errors / 14 warnings**，与 r37/r42 终态逐条一致（无新增）。
- 定向 `npx vitest run` 6 文件 → **53 passed**（`loaderShim` 8、`PluginBackendSelect` 4、
  `glass.scope` 5、`ChatInputActionsRow` 13、`ChannelsPanel` 10、`a11y.guard` 13；
  其中 `a11y.guard.test.ts` 位于 `src/a11y.guard.test.ts`，与 r42 计数吻合）。
- 结论：13 个修改文件 + 4 个新增文件在迁移后的新路径、新 venv 下无踩踏。前端线剩余仍为
  T15/T18 浅色主题运行时读数（受「不操作浏览器」禁令挂起）与 14 条已定性跳过的 exhaustive-deps，
  本轮不派新活。

### 备份项 free_bytes：结项为「当前不可复现的环境耦合」

- 复核 `tests/unit/api/test_backup_{verify,route_prefixes,restore_rehydrate}.py`：三份备份测试
  均无磁盘余量断言，`infra/backup/**` 也不含 4GB 预检；r41 所称「备份项」指向的
  `_check_disk_space`（`infra/selfcheck.py:194`，阈值 1GB）由 `tests/unit/test_selfcheck.py`
  覆盖且当前 9 passed。
- 本机 C: 余量 8.08GB（> 全部阈值），历史红不复现。建议随「测试侧环境耦合」一并按
  「不注入探针、依赖真实磁盘」关闭；如后续再红，按 r41 方案在该用例内注入 `free_bytes`。

### 待拍板（沿用 r44，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 95 条是否按模块继续清零（本轮已清 `search/happy` 26 + 2 文件 10 条；
  余量集中在 `control/device_link` 21 条）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令才能补测。
- 截止时间「2026-11-12 19:30」早于当前日期（2026-12-13），本轮按用户最新指令继续
  巡检执行；若该截止时间仍具约束力，本线应停止派单，请确认口径。



## 巡检派单（2026-12-14 00:12）：第四十六轮（两条线均在跑，只汇总不派活）

> 巡检结论：**两条线均活跃，本轮不派新任务、不改产品代码**。当前在途特性为「深度自升级
> 与自迭代」（`docs/specs/self-evolution/`，T1–T7 全部勾选），后端与前端由同一会话推进。

### 证据

- 后端线：00:00:26 启动 `pytest tests/unit/api tests/unit/agents/test_agent_manager.py -q`
  （PID 35920/38152），00:07:50 结束；00:08 仍在写 `api/routers/evolution.py`，
  23:54–23:59 期间写 `infra/evolution/signals.py`、`update.py`、`test_update_router.py`。
- 前端线：23:01–23:25 写 `EvolutionPanel.tsx/.module.less/.test.tsx`、`api/modules/evolution.ts`、
  `locales/{en,zh}.json`；00:08 又更新 `EvolutionPanel.test.tsx`；巡检时无 tsc/vitest/eslint 在途。
- 工作区仍为本地未提交：`git status` 197 项；已跟踪 154 文件 +7514/−3566，按域 `src/` 88、
  `dashboard/` 29、`tests/` 27、`fnos/` 7、`specs/` 1；新增未跟踪 `infra/evolution/`、
  `api/routers/evolution.py`、`EvolutionPanel.*`、`tests/unit/evolution/` 等。

### 实测红灯（只观测，未介入、未重跑）

- `tests/unit/evolution/test_service.py::test_apply_twice_creates_a_version_chain`
  （`.pytest_cache` 记录于 23:59:45，本轮未重跑）。
- `tests/unit/api/test_acl_gate_coverage.py::test_no_current_admin_symbol_remains`
  （记录于 00:07:50，来自上述 pytest 批次）。
- 与 `docs/specs/self-evolution/tasks.md` T7「验证全绿」的勾选不一致，需由在跑的会话收口后
  按实际结果回填台账。

### 待拍板（沿用 r45，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 95 条是否按模块继续清零（余量集中在 `control/device_link` 21 条）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令才能补测。
- 截止时间「2026-11-12 19:30」已过期；用户本轮再次下达同一指令，按「继续巡检、不打断
  在跑会话」执行，如该时间点仍具约束力请明确指示停止派单。

## 巡检派单（2026-12-14 04:02）：第四十七轮（两条线空闲约 4 小时 → 后端 mypy 批 + 前端回归门）

> 巡检结论：**两条线均空闲，本轮各安排一项并已执行完**。代码侧最后落盘为 00:08
> （`api/routers/evolution.py`、`EvolutionPanel.test.tsx`）；04:02 巡检无 pytest / tsc /
> vitest / mypy / ruff 在途，存活进程经命令行核对只有 8787 静态服务器、WorkBuddy/Tabbit
> 与 MCP server，均与本项目无关，未重启未终止。仍保持本地工作区：不提交、不推送、
> 不删除文件、不操作浏览器。

### 先复核 r46 两条红灯：均已自愈（在跑会话收口后落盘）

- `pytest tests/unit/evolution/test_service.py -q` → **7 passed**（2.07s）。
- `pytest tests/unit/api/test_acl_gate_coverage.py -q` → **3 passed**（5.64s）。
- 自进化 T7 全量复核：`pytest tests/unit/evolution tests/integration/test_evolution_api.py -q`
  → **45 passed**（100.19s），与 `docs/specs/self-evolution/tasks.md` 的勾选一致。

### 后端线本轮：`infra/control/device_link` mypy --strict 清零（25 → 0，零行为变化）

- 基线（本轮实测）：全仓 `mypy --strict src/happyclaw` → **95 errors / 44 files**；
  `device_link` 占 25 条（`agent_tools.py` 13、`today/items.py` 8、`today/collector.py` 2、
  `client.py` 2），与 r45「余量集中在 control/device_link」一致。
- 修法（纯类型收窄，不改运行时语义）：
  - `agent_tools.py`：`reply.get("error")` / `reply.get("result")` 的三元式改「先取值再
    `isinstance` 收窄」（原写法 mypy 无法窄化重复调用，推断出 `Any | dict | None`）；
    截图 / UI 树 / 时间上下文统一改用既有 `_result_of()`；删除两处已失效的
    `# type: ignore[arg-type]`。
  - `today/items.py`：`_alarm_at()` 返回注解由 `datetime | None` 修正为实际的
    `int | None`（毫秒时间戳，调用点本来按 int 使用）；`alarms` 改显式 `list[Any]`；
    `int(first.get(...))` 保留 `cast("Any", …)` 以免把 `None` 转成默认值；三处
    `tz = ZoneInfo(...)` / `tz = UTC` 分支补 `tz: tzinfo` 前置注解。
  - `today/collector.py`：`cfg` 显式 `dict[str, Any]`；事件 `data` 改先取值再收窄。
  - `client.py`：capture 帧 `body` 同样先取值再收窄；心跳 `writer` 在首次赋值处显式
    `asyncio.StreamWriter | None`（while 条件已把 `self._writer` 窄成非 Optional）。
- 验证：
  - `mypy --strict src/happyclaw/infra/control/device_link` → **Success**（10 文件）。
  - 全仓 `mypy --strict src/happyclaw` → **95 → 70 errors / 44 → 40 files**，无新增错误。
  - `pytest tests/unit/device_link -q` → **56 passed**（24.71s）。
  - `ruff check` 该目录 14 条均为 HEAD 既有问题（UP035/UP041/SIM105/SIM102/SIM108），
    已用 `git show HEAD:` 四文件副本 + `--config pyproject.toml` 逐条对照，本轮新增行 0 条。

### 前端线本轮：自进化新特性回归门（只读验证，无新增可验证节点）

- `npx tsc -b` → exit 0。
- `npx eslint .` → **0 errors / 14 warnings**，与 r37/r42/r45 终态逐条一致。
- 定向 `npx vitest run` 3 文件（`EvolutionPanel.test.tsx` 4、`PluginBackendSelect.test.tsx` 4、
  `glass.scope.test.ts` 5）→ **13 passed**（90.04s）。
- 结论：00:08 收尾的自进化前端改动在新路径、新 venv 下全绿；前端线剩余仍只有
  T15/T18 浅色主题运行时读数（受「不操作浏览器」禁令挂起）与 14 条已定性跳过的
  exhaustive-deps，本轮不新增改动。

### 待拍板（沿用 r46，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 70 条是否按模块继续清零（当前最大头：`api/routers/chat/ws.py`、
  `infra/bao/followup.py`、`api/routers/dsh_compat.py` 各 4 条，均属其他在途线文件）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令才能补测。
- 截止时间「2026-11-12 19:30」早于当前日期（2026-12-14）；本轮按「空闲即派下一轮」
  继续执行，若该时间点仍具约束力请明确指示停止派单。

## 巡检派单（2026-12-14 08:05）：第四十八轮（两条线近期均有活动，只汇总不派活）

> 巡检结论：**两条线距巡检均不足 1 小时有落盘，未达「长时间空闲」判定，本轮不派新任务、
> 不改产品代码、不重跑测试**。当前无 pytest / tsc / vitest / mypy / ruff / vite 在途进程
> （经命令行逐一核对，存活进程仅 8787 静态服务器与编辑器/系统组件，均与本项目无关），
> 未重启未终止。仍保持本地工作区：不提交、不推送、不删除文件、不操作浏览器。

### 证据

- 仓库路径变更确认：Octop 现位于 `e:\HAPPYclaw\projects\Octop`（根目录旧路径已不存在），
  工作区仍为本地未提交（与 r46 盘点一致，本轮未重新统计）。
- 后端线：07:21:33 写 `infra/evolution/service.py`，07:22:25 / 07:22:40 分别更新
  `tests/unit/evolution/test_service.py` 与 `tests/integration/test_evolution_api.py`，
  07:22:06 / 07:22:56 有 pytest `__pycache__` 落盘（说明该时段在跑自进化测试批次），
  距巡检约 39 分钟。
- 前端线：06:59 生成 `dashboard/src/styles/tokens.generated.css`，07:04–07:06 重新构建
  `src/happyclaw/dashboard/` 产物（index.html / assets / workbox / sw.js）；近 4 小时内
  无前端源码特性改动，属构建/生成步骤。
- 自进化线仍由同一会话推进（承接 r46/r47 观测，`docs/specs/self-evolution/`）。

### 实测红灯（只观测，未介入、未重跑）

- `.pytest_cache/lastfailed` 当前仅一条：
  `tests/unit/evolution/test_service.py::test_apply_twice_creates_a_version_chain`
  （对应 07:22 前后的 pytest 批次）。该用例 r47 曾验证自愈（7 passed），07:21 的
  `service.py` 改动又将其打破，属在跑会话收口范围，本轮未介入、未重跑。

### 待拍板（沿用 r47，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 70 条是否按模块继续清零（最大头属其他在途线文件）。
- bench 派单阈值口径。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令。
- 截止时间「2026-11-12 19:30」早于当前日期；本轮按「活跃即只汇总」继续执行，
  若该时间点仍具约束力请明确指示停止派单。

## 巡检派单（2026-12-14 12:02）：第四十九轮（两线空闲超 4 小时，按「空闲即派下一轮」派单）

> 巡检结论：后端线最后落盘 07:22（evolution 测试批次），前端线最后源码级写入
> 06:59（tokens.generated.css）+ 07:04–07:06 构建产物，至本轮巡检（12:02）均无新
> 写入，且无 pytest / tsc / vitest / mypy / ruff / vite 在途进程（逐一核对），判定
> 空闲，按约定派下一轮任务并执行完毕。全程本地工作区：不提交、不推送、不删除
> 文件、不操作浏览器。

### 本轮派单与执行

**后端线：自进化红灯复核（只读验证 + 缓存陈旧条目定性）**

- 复现 r48 红灯：`pytest tests/unit/evolution/test_service.py::test_apply_twice_creates_a_version_chain`
  → not found。07:22 的测试改动已把该用例重命名为
  `test_reapplying_identical_content_is_refused`，语义由「重复应用生成版本链」改为
  「拒绝重复应用相同内容」，与 07:21 `service.py` 新语义对齐。
- 实测回归：`pytest tests/unit/evolution -q` → **36 passed**（22.90s）；
  `pytest tests/integration/test_evolution_api.py -q` → **10 passed**（88.30s）。
- `.pytest_cache/v/cache/lastfailed` 中的旧用例名为陈旧残留（仅影响 `--lf` 选择，
  用例已不存在，无实际影响）；按只读保护不清理缓存文件。
- 结论：r48 红灯已由在跑会话 07:22 的测试改动自愈，后端线当前无红灯。

**前端线：插件融合 T4.2 已安装页合并统一列表（新可验证节点）**

- 改动：
  - `dashboard/src/pages/Admin/Plugins/InstalledPluginsPanel.tsx`：数据源由
    `GET /plugins` + `GET /plugins/dsh-installed` 双请求改为单请求
    `GET /plugins/unified`；删除独立 DSH 区块，DSH 行并入同一卡片/表格列表；
    新增「来源」列（Octop/DSH 徽标）；状态列按来源分发（DSH 行展示
    state/reason 的运行时标签）；启用列对 DSH 行渲染禁用开关 + Tooltip
    「由 DSH 运行时总开关控制」（后端无单插件启停接口，如实呈现不伪造可操作）；
    卸载按来源路由（octop → `DELETE /plugins/{id}`，dsh →
    `DELETE /plugins/market/dsh/plugin`，默认卸当前版本）；详情抽屉按来源展示
    install_dir/source_url，DSH 行附「无界面扩展属预期」说明。
  - `dashboard/src/api/modules/plugins.ts`：`UnifiedPluginRow` 补齐后端已返回的
    `install_dir`/`source_url` 字段。
  - `dashboard/src/pages/Admin/Plugins/index.module.less`：移除废弃的
    `.dshInstalled*` 样式，新增 `.dshNoSurfaceNote`。
  - `dashboard/src/locales/zh.json`、`en.json`：新增 `colSource`、
    `dshRuntimeControlled`、`dshUninstallConfirm/Success/Failed`、
    `dshSourceUrlLabel`；删除已无使用的 `dshInstalledTitle/Hint/Manage/Source`
    （保留 `dshInstalledLocalSource`），中英同步。
  - 新增 `dashboard/src/pages/Admin/Plugins/InstalledPluginsPanel.test.tsx`
    （合并列表 / DSH 状态与禁用开关 / 按来源路由卸载）。
- 验证：
  - `npx tsc -b` → exit 0。
  - `npx eslint` 三个改动文件 → 0 errors。
  - `npx vitest run`（InstalledPluginsPanel 3 + EvolutionPanel 4 +
    PluginBackendSelect 4 + ChatInputActionsRow 13）→ **24 passed / 4 files**。
  - `pytest tests/unit/i18n -q` → **96 passed**（locale 键对齐/占位符/使用率）。
- 测试侧发现（仅在本测试文件内局部规避，不改生产代码）：全局 setup 的
  react-i18next mock 每次渲染返回新 `t`，凡 fetch 依赖 `[t]` 的面板在测试环境会
  进入重取循环；面板测试内以稳定 `t` 覆盖。若后续面板测试普遍需要，可考虑把
  稳定 `t` 上移到全局 setup（本轮未动，避免扰动 96 项 i18n 与既有用例基线）。

### 还剩什么（下一轮派单建议）

- 插件融合 T5.4 [~]：隔离实例 + 两个真实市场包的完整对话级验证（此前仅合成
  bundle 入口探针通过）；涉及真实 npm 安装与真实 turn，留待下一轮专轮执行。
- 「待拍板」清单沿用 r48：fnos/native 品牌改名策略（优先级最高）、T6.4 在线库
  损坏后自动隔离重建、全仓 mypy 剩余 70 条、bench 派单阈值口径、前端 T15/T18
  浅色主题运行时读数（需解除「不操作浏览器」禁令）。
- 截止时间「2026-11-12 19:30」早于当前日期；本轮按「空闲即派下一轮」继续执行，
  若该时间点仍具约束力请明确指示停止派单。


## 巡检派单（2026-12-15 04:00）：第五十轮（两条线空闲约 4 小时，各安排一项并执行）

> 巡检结论：**两条线均空闲**——后端源码最后落盘 12-14 23:52（自进化线
> `infra/server_boot.py`、`evolution/eval/golden.py` 等），前端源码最后落盘 12-15 00:15
> （`DocumentPreviewCore.excelGuard.test.tsx`）；至 04:00 巡检无 pytest / tsc / vitest /
> mypy / ruff / vite 在途（存活 node/python 进程经命令行逐一核对：MCP server、Tabbit、
> WorkBuddy、8787 静态服务器、`D:\xkx` 的 vite dev，均与本项目无关，未重启未终止）。
> 基线实测：后端 `mypy --strict src/happyclaw` → **70 errors / 40 files**（与 r47 一致）；
> 前端 `npx tsc -b` exit 0、`npx eslint .` **0 errors / 14 warnings**（与 r37/r42/r45/r47
> 逐条一致）。`.pytest_cache/lastfailed` 仍为 r49 已定性的陈旧用例名
> （`test_apply_twice_creates_a_version_chain` 已重命名，文件内不存在），按只读保护不清理。
> 仍保持本地工作区：不提交、不推送、不删除文件、不操作浏览器。

### 后端线本轮：chat / bao 核心路径 mypy --strict 批次（70 → 54）

- 批次范围（13 条 → 0，全部为核心对话与「宝」路径，不含其他在途线文件）：
  `api/routers/chat/ws.py` 4、`api/routers/chat/serialize.py` 1、
  `infra/bao/followup.py` 4、`api/routers/bao/routes_dispatch.py` 3、
  `api/routers/bao/snapshot.py` 1。
- 根因与修法（纯类型收窄，零运行时语义变化）：
  1. **7 条协议冲突**（`chat/ws.py` ×4、`bao/routes_dispatch.py` ×3）：`ChatTurnBody`
     的 `reasoning_mode` / `conversation_mode` 是 `Literal[...] | None`，而
     `DashboardTurnLike` 把同名字段声明成可变属性 `str | None`——可变属性要求类型不变
     （invariance），窄化后的 `Literal` 无法满足。改法：协议里这两项改为**只读
     `@property`**（协变），实现体上的可变字段即可相容；运行期协议不参与实例化，
     无任何行为变化。
  2. `chat/serialize.py:434`：`SqliteSaver.list()` 形参是 `RunnableConfig | None`，
     传入的是等价纯 dict（langgraph 只按 `configurable` 取值），就地 `cast("Any", config)`。
  3. `bao/snapshot.py:149`：仓储 `to_dict()` 是鸭子类型 Any，按返回契约
     `cast("dict[str, Any]", ...)` 收窄（两处返回点）。
  4. `infra/bao/followup.py:59-62`：`getattr(server, "services", None)` 被推断成
     `Any | None`，四处属性访问报 union-attr；改为显式 `services: Any` 注解，
     缺失时仍按原样抛 `AttributeError`（不新增兜底、不改变失败语义）。
- 验证：
  - `mypy --strict` 六文件（含 `infra/gateway/process/dashboard_turn.py`）→ **Success**；
  - 全仓 `mypy --strict src/happyclaw` → **70 → 54 errors / 40 → 34 files**，无新增
    （`api/bridge_peer.py` 的 3 条同源协议冲突随 #1 一并清零，故总量降 16）；
  - `pytest tests/unit/gateway/test_bao_followup.py tests/unit/api/test_bao.py
    tests/unit/api/test_chat_serialize.py tests/unit/api/test_chat_history.py
    tests/unit/gateway/test_processor_conversation_mode.py tests/unit/bridge/test_peer_turn.py -q`
    → **89 passed**（33.34s）；
  - `ruff check` 四改动文件仅 `chat/serialize.py` 一条 I001——已用 `git show HEAD:` 副本
    + `--config pyproject.toml` 复现同一条（函数内延迟导入块的历史漂移），按「不顺手
    清理」保留。
- 剩余：全仓 mypy 54 条（最大头转为 `infra/dsh/**` 与 `api/routers/dsh_compat.py` 等
  DSH 线文件，属其他在途线，跨线清理仍需拍板）；T6.2「编辑点已穷尽」结论不变。

### 前端线本轮：Excel 预览「文件过大」从通用失败中拆出（体验打磨 + 用例真实化）

- 起点：00:14 新增的体积守卫（`EXCEL_MAX_BYTES = 20 MB`，先于 `xlsx.read()` 拦截）
  逻辑正确，但界面落回通用「无法加载预览」并保留「重试」——同一文件重试必然再次失败，
  属误导性可操作项；同时其单测**并未真正走到守卫**。
- 改动（仅 4 处，均在既有文件内）：
  1. `DocumentPreviewCore.tsx`：错误态联合类型加 `"tooLarge"`；体积超限分支改设
     `"tooLarge"`；渲染层新增该态文案，且该态**不渲染重试按钮**（`error !== "tooLarge"`
     守卫）。`EXCEL_MAX_BYTES` 自身的拦截逻辑与既有截断行/列上限未动。
  2. `locales/zh.json` / `en.json`：`workspace.mediaTooLarge` 中英同步
     （「文件超过 20 MB，已跳过预览；如需查看请下载后打开」/ "File is larger than
     20 MB — preview skipped. Download it to open."）。
  3. `DocumentPreviewCore.excelGuard.test.tsx`：**修掉用例的假绿**——jsdom 的 `Blob`
     没有 `arrayBuffer()`，原用例在「读取字节」一步就抛
     `TypeError: blob.arrayBuffer is not a function`，恰好落进通用失败文案而"通过"，
     守卫本身从未被执行。改为传入显式实现 `arrayBuffer()` 的 21 MB Blob 替身，
     断言：含「20 MB」、不含「无法加载预览」、无 Retry 按钮、`xlsx.read` 未被调用。
- 验证：`npx vitest run src/components/DocumentPreviewCore.excelGuard.test.tsx` → **1 passed**
  （修前该用例为假绿，修法后先红后绿）；`npx tsc -b` → exit 0；
  `npx eslint` 两个改动文件 → 0 errors（仅 `filename` 一条属 r33/r37 已定性的有意省略）；
  `npx prettier --check` 四文件全绿（`git diff -U0` 复核 `DocumentPreviewCore.tsx` 仅 5 个
  hunk，均为本轮改动，无格式化外溢）；`pytest tests/unit/i18n -q` → **96 passed**（键对齐/
  占位符/使用率）。
- 顺带核查：`src/components/GlassLens/liquidglRuntime.ts` 已由 `engine.ts:12` 动态引用，
  不是死代码；`a11y.guard.test.ts` + `glass.scope.test.ts` 复跑 **18 passed**。
- 剩余（不变）：T15/T18 浅色主题运行时读数仍需解除「不操作浏览器」禁令；14 条
  `exhaustive-deps` 维持已定性跳过（本轮未新增、未改动）。

### 待拍板（沿用 r49，无新增）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 54 条是否跨线继续清零（余量已集中在 DSH 线文件）。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令。
- 截止时间「2026-11-12 19:30」早于当前日期（2026-12-15）；本轮按「空闲即派下一轮」
  继续执行，若该时间点仍具约束力请明确指示停止派单。



## 巡检派单（2026-12-15 20:08）：第五十一轮（前端线活跃不碰；后端 evolution/hitl 子线在途，仅在 13 个干净核心文件上做 mypy --strict 收口）

> 巡检结论（20:08）：**前端线活跃，不碰**——`dashboard/src` 最后落盘 19:57，会话进行中
> 又于 20:33 / 20:37 / 20:39 持续改写 `PwaDebug/index.tsx`、locales，多个 node/vite 进程在跑。
> **后端并非全空闲**：核心 mypy / OOP 区自 12:12 起约 8h 无落盘，但会话进行中另有会话
> 20:31 编辑 `infra/evolution/mining.py`、20:32 编辑 `infra/gateway/hitl/store.py`——
> evolution / hitl 子线在途。故本轮只在 **vs HEAD 干净、非 DSH、非 evolution、非在途 mixin、
> 非 `git status` 已改** 的 13 个核心文件上做纯类型收窄，不与任何在途线交叉、无共享导入。
> 仍保持本地工作区：不提交、不推送、不删除文件、不操作浏览器。基线（r50）：
> `mypy --strict src/happyclaw` → **54 errors / 34 files**。

### 后端线本轮：13 个干净核心文件 mypy --strict 收口（54 → 39，清零 15 条）

- 批次范围（13 文件，全部 vs HEAD 干净、非在途线）：
  `infra/utils/proxy_env.py`、`api/middleware/access_token.py`、
  `infra/utils/startup_timing.py`、`cli/commands/selfcheck.py`、
  `infra/plugins/sandbox/audit.py`、`infra/plugins/sandbox/gate.py`、
  `infra/plugins/market/pipeline.py`、`infra/agents/memory/client.py`、
  `infra/sidecar/app.py`、`infra/migration/happyclaw_upgrade.py`、
  `api/routers/cron.py`、`api/routers/backup.py`、`api/routers/runtime.py`。
- 根因与修法（**纯类型收窄 / 注解补全，零运行时语义变化**）：
  1. `cast(...)` 收窄（7 处）：`proxy_env.py` 返回目标 dict；`sandbox/audit.py` 的
     `reason`；`sandbox/gate.py` 的 `raw: str | Path`；`market/pipeline.py` 的
     `current: Mapping[str, Any]`；`sidecar/app.py` 的 lambda
     `Callable[[Any], None]`；`api/routers/cron.py` 的 `list_runs` 返回；
     `api/routers/runtime.py` 的缓存项。
  2. 显式注解（3 处）：`access_token.py` 的
     `headers: list[tuple[bytes, bytes]]`；`startup_timing.py` 的 `created: float`；
     `selfcheck.py` 补 `TypedDict`/`Any`（`messages: list[Any]`、返回
     `dict[str, list[Any]]`）。
  3. 重导出补齐：`memory/client.py` 的 `__all__` 增补 `require_agent_owner_row`，
     修 attr-defined 重导出。
  4. 变量重命名 + 显式守卫：`migration/happyclaw_upgrade.py` 两处把被重新赋值的
     `asset` 重命名为 `matched`（避免与 for 循环变量 `asset` 类型冲突），并在
     `after_data_first` 处加 `matched is not None and` 显式收窄——修掉中途我自己
     引入的 1 条 union-attr。
  5. `api/routers/backup.py`：`return bool(...)` 收窄为确定布尔。
- 验证：
  - 全量 `mypy --strict src/happyclaw`：**54 → 39 errors / 34 → 21 files**；
    `before` ↔ 最终日志 `Compare-Object` 比对：**正好 15 处清零、0 处由我新增**。
    中途有一次「after」跑检出 `evolution/mining.py` 7 条新错 + 我引入的 1 条
    union-attr：7 条来自另一会话 20:31 中途编辑 `mining.py`（已确认 `mining.py` 不
    import 我改的任何文件），且最终全量重跑已不在 39 之列；我引入的 1 条已用显式
    `is not None` 守卫修复。
  - 最终 21 个报错文件**无一在我改动的 13 个内**，分类：DSH 线 27 条
    （`infra/dsh/**` + `api/routers/dsh_compat.py` + `plugins/runtime/dsh_plugin.py`，
    需跨线拍板）、在途会话已改文件 11 条（`infra/setup/tls/manager.py`、
    `api/routers/settings.py`、`infra/usage/report.py`、`api/deps.py`、
    `api/routers/agent_tools.py`、`plugins/runtime/happyclaw_plugin.py`，避碰不动）、
    插件融合契约 1 条（`plugins/profile/market_source.py` 的 `discover(roots=)`）。
  - `ruff check` 13 个改动文件 → **全绿**（先发现 5 条均为 HEAD 既有、非我引入：
    `client.py` I001、`pipeline.py` UP035 / UP017、`audit.py` UP017、
    `happyclaw_upgrade.py` B007；`--fix` 自动修 9 条导入 / `timezone.utc→datetime.UTC`
    等价改写，手动把未用循环变量 `normalized`→`_normalized`）。**未跑 `ruff format` 全量**：
    会在他人既有行上制造 churn，仅保证本轮新增行格式合规。
  - 目标 `pytest` 无回归：`test_happyclaw_upgrade.py`、`test_sandbox.py`、
    `market/test_upgrade.py`、`market/test_uninstall.py`、`test_proxy_env.py`、
    `test_sidecar_app.py`、`api/test_strong_memory.py` → **53 passed**（166s）。
- 剩余：全仓 mypy 39 条（DSH 27 + 在途已改文件 11 + 插件契约 1，均非本轮可独立清）；
  前端线、后端 evolution / hitl 子线活跃不碰；T6.2「编辑点已穷尽」结论不变。

### 前端线本轮：活跃中，不派活、不打断

- 20:08 巡检 `dashboard/src` 最后落盘 19:57，会话期间又于 20:33（zh.json）、20:37
  （en.json）、20:39（PwaDebug/index.tsx）持续改写，判定在正常运行；按规则**不重复
  派活、不触碰任何前端文件**。本台账不记录前端在途改动细节。

### 待拍板（沿用 r50，更新 mypy 余量）

- fnos/native 品牌改名 + 已部署包迁移策略（优先级最高）。
- T6.4 在线库损坏后自动隔离重建（会改动用户数据）。
- 全仓 mypy 剩余 **39 条**（r50 为 54）是否跨线继续清零：余量已集中在 DSH 线（27）
  与在途会话已改文件（11），跨线清理仍需拍板。
- bench 派单阈值口径（暖态散布 ±0.5–1.2s 下 <1s 收益不可分辨）。
- 前端 T15/T18 浅色主题运行时读数需解除「不操作浏览器」禁令。
- 截止时间「2026-11-12 19:30」早于当前日期（2026-12-15）；本轮按「空闲即派下一轮」
  继续执行，若该时间点仍具约束力请明确指示停止派单。



