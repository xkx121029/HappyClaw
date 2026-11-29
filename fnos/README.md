# HappyClaw — 飞牛 FnOS 安装包

本目录包含将 [TencentCloud/Octop](https://github.com/xkx121029/HappyClaw) 打包为飞牛 fnOS `.fpk` 安装包所需的全部文件，并附带自动同步上游 + 自动构建的 GitHub Actions。

## 首次使用

HappyClaw 单人版启动后即绑定本机使用者：没有注册、登录、邀请，也没有团队成员与角色，打开 Web 控制台就能用。

> FnOS 安装包目前仍沿用旧版账号向导（兼容保留）：向导里填写的用户名与密码，是这台设备唯一本机账号的兼容凭据，不会创建多用户体系。密码至少 8 位，且必须同时包含字母和数字（过于常见的密码如 `HappyClaw123` 会被拒绝，无效输入会在安装时直接提示）。旧版会把初始凭据写到应用共享数据目录的 `happyclaw-login.txt`；单人化接口落地后不再需要登录。

### 官方命令行管理

本地版安装后自动注册官方 CLI 到 PATH（`/usr/local/bin/happyclaw` → `happyclaw-cli`），SSH 进飞牛即可使用全部官方管理命令（以 root 或 happyclaw-native 身份执行最顺）：

```bash
happyclaw --help            # 官方 CLI 全部子命令
happyclaw version
happyclaw provider list     # 模型 provider
happyclaw agent list        # 专家/Agent
happyclaw skills --help     # 技能管理
happyclaw backup --help     # 备份/恢复
```

> `happyclaw user` 系列属于旧版多用户兼容命令，单人版不再需要账号管理，`happyclaw user passwd` 也不再是改密入口。

> 注意：不要手动执行 `happyclaw run`（会与飞牛应用中心托管的服务实例抢 8089 端口）；Web 服务一律由应用中心启停。

## 两种安装包

仓库同时产出 **四款** `.fpk`，用于满足不同部署偏好与 CPU 架构：

| 版本 | 包名 | 体积 | 运行方式 | 依赖 |
|------|------|------|----------|------|
| **Docker 精简版** | `HappyClaw-fnos-docker-lite-<ver>.fpk` | ~340 KB | 飞牛拉取 `ghcr.io/xkx121029/happyclaw:<本包版本>`（默认标签，`amd64` / `arm64`） | 宿主需有 Docker。不含虚拟桌面、本地向量和 OCR |
| **Docker 完整版** | `HappyClaw-fnos-docker-<ver>.fpk` | ~340 KB | 飞牛拉取 `ghcr.io/xkx121029/happyclaw:<本包版本>-full`，重启不再重拉 | 宿主需有 Docker，且能访问 `ghcr.io`。含桌面、OCR 和本地向量 |
| **本地版 x86_64** | `HappyClaw-fnos-native-amd64-<ver>.fpk` | ~200 MB | 复用飞牛「Python 3.12」+ 包内核心依赖与前端 | 无需 Docker |
| **本地版 ARM64** | `HappyClaw-fnos-native-arm64-<ver>.fpk` | ~200 MB | 同上，site-packages 为 aarch64；勿装到 x86 | 无需 Docker；ARM 飞牛无 Docker 时再用 |

- **Docker 版**实现为 FnOS `docker-project`：包体只含 `docker-compose.yaml` 与向导配置，运行时由飞牛从 GHCR 拉取镜像。x86 / ARM 飞牛各用同一份 FPK，Docker 按本机架构拉对应镜像层。需要虚拟桌面、OCR 或本地向量时选完整版；否则选精简版。两份镜像都带前端和 Node.js 20（`node` / `npm` / `npx`）。完整版内置 `desktop` 桌面控制但不会自动启动；Playwright Chromium 不预装，可在控制台按需安装。精简版不含桌面、OCR 和本地向量。
- **本地版**实现为 FnOS 原生 `app`：解释器复用飞牛「Python 3.12」开发工具；包内是 HappyClaw 核心依赖与前端。专家 shell / 技能若要跑 `node` / `npx`，会复用飞牛已装的 Node.js（不强制安装）。扩展里的 `.so` 与 CPU 架构绑定，因此 x86 与 ARM 各打一份；装错架构会在安装或启动时报错。

> 上述包随正式版一起挂在 **`v*` GitHub Release** 上（例如 [v0.9.31](https://github.com/xkx121029/HappyClaw/releases/latest)）：`HappyClaw-fnos-docker-lite-<ver>.fpk` / `HappyClaw-fnos-docker-<ver>.fpk` / `HappyClaw-fnos-native-amd64-<ver>.fpk` / `HappyClaw-fnos-native-arm64-<ver>.fpk`。

## 目录结构

```
fnos/
├── README.md
├── docker/                 # Docker 版（docker-project）
│   ├── manifest            # 应用元信息（platform=all / 名称/版本/桌面入口等）
│   ├── ICON.PNG / ICON_256.PNG
│   ├── LICENSE             # 复用仓库根 LICENSE（MIT）
│   ├── cmd/                # 生命周期脚本（main / install_callback / config_callback 等）
│   ├── config/
│   │   ├── privilege       # 权限声明（docker-happyclaw 用户）
│   │   └── resource        # 资源声明（docker-project + 数据共享目录）
│   ├── wizard/
│   │   ├── install       # 安装向导（旧版账号兼容表单 + 接下来怎么用）
│   │   ├── config        # 应用「设置」窗口（旧版改密入口，不展示明文密码）
│   │   ├── upgrade       # 升级说明（不改网页密码）
│   │   └── uninstall     # 卸载向导（数据清理方式）
│   ├── app/
│   │   ├── docker/
│   │   │   └── docker-compose.yaml   # 引用 ghcr.io/xkx121029/happyclaw:<version>；卷挂 TRIM_DATA_SHARE_PATHS
│   │   └── ui/
│   │       ├── config                # 桌面图标入口
│   │       └── images/icon-{64,256}.png
│   └── Dockerfile          # 从仓库源码构建镜像，安装 desktop extra（不预装 Chromium）
└── native/                 # 本地版（非 Docker 的 FnOS 原生 app）
    ├── manifest            # platform=x86（ARM 包构建时改为 platform=arm）+ 原生 app 元信息
    ├── cmd/                # 生命周期脚本（main / install_callback / config_callback）
    ├── config/
    │   ├── privilege       # 权限声明（root，用于 sudo / 远程桌面等）
    │   └── resource        # data-share + usr-local-linker
    ├── app/
    │   ├── bin/happyclaw       # 启动器（复用飞牛 Python 3.12，启动 happyclaw init/run）
    │   ├── wizard/config.template   # 「设置」窗口表单模板（渲染当前用户名后落到已安装包 wizard/config）
    │   └── ui/             # 桌面图标入口
    └── wizard/             # 安装/配置/卸载/升级向导
```

## 版本号映射

飞牛应用中心比较 `manifest` 的 `version` 时只保留开头的 `x.y.z`。[社区文档](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/manifest.md)里的示例包括 `1.0.0` 和 `2.1.3-beta`，但 `1.0.2b6` 与 `1.0.2b7` 都会被看成 `1.0.2`，商店判定已安装相同或更高版本，无法升级。第四段构建号也不参与这次比较。

HappyClaw 发版号是 PEP 440，beta 写成 `X.Y.ZbN`。`scripts/fnos/store_version.sh` 在打包时把 beta 编进 patch，只写进 FPK 的 `manifest`。beta 序号 N 为 1–99：

| HappyClaw（`pyproject.toml`） | 应用中心版本 |
|---------------------------|----------------|
| `X.Y.ZbN` | `X.Y.(Z×100+N)` |
| `X.Y.Z` | `X.Y.(Z×100+100)` |

| HappyClaw | 应用中心版本 |
|-------|----------------|
| `1.0.2b8` | `1.0.208` |
| `1.0.2b10` | `1.0.210` |
| `1.0.2` | `1.0.300` |
| `1.0.3b1` | `1.0.301` |
| `1.0.3` | `1.0.400` |

上面几行的大小关系与 PEP 440 一致：`1.0.2b8` < `1.0.2b10` < `1.0.2` < `1.0.3b1` < `1.0.3`。已安装的旧 beta 在商店侧只剩 `1.0.2`，因此能升到 `1.0.208`。

打进包里的镜像标签和 `.fpk` 文件名仍用 PEP 440，来自 `pyproject.toml`。仓库里两个 `manifest` 的 `version` 和 `fnos/docker/app/docker/docker-compose.yaml` 的 `image` 都是占位 `0.0.0`，发版不改。`scripts/build-fpk.sh` 打包时写入商店版本和真实镜像标签。

打包只接受 `X.Y.Z` 和 `X.Y.ZbN`。`1.0.2a1`、`1.0.2rc1`、`1.0.2b0`、`1.0.2b100`，以及带 `.dev` 的版本会失败。

## 工作机制

1. **发版链路**：`v*` tag → `release.yml`（PyPI + GitHub Release）与 `docker-publish.yml`（GHCR / Hub）并行；Release 成功后自动 `workflow_dispatch` 本工作流。
2. **镜像复用**：不再重新 build 镜像。`ensure-image` 等待默认精简版 `ghcr.io/xkx121029/happyclaw:{version}`（docker-publish 推送到 GHCR / Docker Hub 的 amd64+arm64 清单）。完整版 `:{version}-full` 只有 amd64 和 arm64 都推送成功才会出现；缺了它仍会打精简版飞牛包，并在 Release 下载区去掉对应链接。Docker 版 `.fpk` 仅打包 compose，运行时拉取该镜像。
3. **Wheel 复用**：Native 版优先从同版本 GitHub Release（`v*`）下载 `happyclaw-*.whl`；若缺失再回退源码构建前端 + wheel。
4. **安装包发布**：`fpk` / `native` / `native-arm64` job 用 `scripts/build-fpk.sh` 打包。官方 fnpack 只有 linux-amd64，ARM 本地版先在 `ubuntu-24.04-arm` 上装好 aarch64 `site-packages`，再回到 amd64 runner 打包。`.fpk` 挂到同一个 `v*` GitHub Release（与 wheel、桌面包并列），再上传到 COS `happyclaw/release/<version>/`。

## 本地构建 .fpk（无需 Docker）

```bash
bash scripts/build-fpk.sh            # 完整 Docker、精简 Docker、当前机器架构的本地版
bash scripts/build-fpk.sh docker     # 完整版 → dist/HappyClaw-fnos-docker-<version>.fpk
bash scripts/build-fpk.sh docker-lite # 精简版 → dist/HappyClaw-fnos-docker-lite-<version>.fpk
bash scripts/build-fpk.sh native     # 仅本地版 → dist/HappyClaw-fnos-native-amd64-<version>.fpk
FPK_ARCH=arm64 bash scripts/build-fpk.sh native   # ARM 本地版（需已放入 aarch64 site-packages）
```

`.fpk` 为「双层 gzip tar」：外层含 `app.tgz / cmd / config / wizard / ICON.PNG / ICON_256.PNG / LICENSE / manifest`，内层 `app.tgz` 含 `app/` 内容。

## 在飞牛上安装

1. 飞牛「应用中心 → 设置 → 手动安装应用」选择对应 `.fpk`：
   - 已装 Docker，不需要虚拟桌面、OCR、本地向量 → `HappyClaw-fnos-docker-lite-<version>.fpk`
   - 已装 Docker，需要这些能力 → `HappyClaw-fnos-docker-<version>.fpk`（x86 / ARM 通用）
   - 不想依赖 Docker、x86_64 飞牛 → `HappyClaw-fnos-native-amd64-<version>.fpk`
   - 不想依赖 Docker、ARM64 飞牛 → `HappyClaw-fnos-native-arm64-<version>.fpk`（不要装到 x86）
2. 安装向导里的账号表单是旧版兼容项；单人版不创建多用户体系，启动后直接使用本机使用者。
3. 等到应用中心显示「运行中」再点「打开」，或用浏览器访问 Docker 版 `http://<设备IP>:8088` / 本地版 `http://<设备IP>:8089`。
4. 打开控制台后到「设置 → 模型」配置 API Key。Docker 版首次会从 `ghcr.io` 拉取与本包版本相同的镜像（设备需能访问 GitHub Container Registry），请等下载完成；之后重启不会重拉。容器数据挂在飞牛 `data-share`（`TRIM_DATA_SHARE_PATHS`，一般为 `/volX/@appshare/happyclaw/data`），应用重启后保留。本地版无需联网拉镜像。Playwright Chromium 不预装，需要远程浏览器时在控制台按需安装。

> Docker 版端口 `8088`，本地版端口 `8089`（飞牛端口映射与桌面图标均据此）。`desktop` 桌面控制只装在完整版 Docker 镜像里，启用前不会启动。
