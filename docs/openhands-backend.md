# OpenHands 后端接入

OpenHands 已作为 HappyClaw 后端的一个**编码 Agent 引擎**接入，通过标准 FastAPI 路由对外提供能力。

## 架构

```
Dashboard / API client
        │  POST /api/openhands/run
        ▼
api/routers/openhands.py          (FastAPI, get_server DI, 输入校验)
        ▼
infra/openhands/engine.py         (OpenHandsEngine, 延迟探测 + 子进程隔离)
        ▼  subprocess (隔离解释器 .tools/openhands-venv)
infra/openhands/runner.py         (openhands.sdk: LLM/Agent/Conversation/Tool)
        ▼
OpenHands SDK 执行任务，验收注入 agent_gate.py quick
```

**为什么不把 SDK 直接装进主 venv：**
- OpenHands SDK 1.21 依赖 170+ 包（litellm、boto3、fastmcp 等），与 HappyClaw 主后端依赖存在冲突风险。
- 隔离运行器让后端启动零成本：不 import SDK，只有真正发起编码任务时才拉起隔离解释器；SDK 缺失时 `/api/openhands/status` 优雅返回 `available: false` + 安装指引，不影响主服务。

## 端点

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/api/openhands/status` | 返回 `{available, runtime, hint, details}` |
| `POST` | `/api/openhands/run` | 执行一次自治编码任务，返回 `{ok, task, detail, error, raw}` |

`POST /api/openhands/run` 请求体：
```json
{
  "task": "修复 ruff I001 并让 gate 变绿",
  "workspace": "E:/HAPPYclaw/projects/HappyClaw",
  "model": "gpt-5.5",
  "api_key": "...",
  "base_url": "...",
  "accept_gate": true
}
```
- `api_key` / `base_url` 可选，未传时读环境变量 `LLM_API_KEY` / `LLM_BASE_URL`；密钥不回显。
- `workspace` 默认服务端 home 目录；`accept_gate` 默认 `true`，会把 `python tools/agentic/agent_gate.py quick` 作为验收线追加到任务。

## 启用运行时

```bash
python tools/agentic/bootstrap.py install-openhands
# 或自定义解释器：
export HAPPYCLAW_OPENHANDS_PYTHON=/path/to/python
```

**Windows 注意：** OpenHands 官方仅支持 Windows via WSL（原生 Windows 下 `pywin32` 的 `pywintypes`/`_win32sysloader` DLL 会加载失败）。在 WSL 中启动 HappyClaw 后端并指向 WSL 内的隔离解释器即可完整运行；原生 Windows 下引擎会如实报告 `available: false`。

## 验证

```bash
uv run pytest tests/unit/openhands tests/unit/api/test_openhands_api.py -q
```
测试用注入的 executor 模拟隔离解释器，不依赖 SDK 是否安装。
