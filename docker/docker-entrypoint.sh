#!/usr/bin/env bash
# =============================================================================
# HappyClaw 容器入口脚本
#
# 环境变量:
#   HOME                      — 必须为 /data，使 ~/.happyclaw 映射到数据卷
#   HAPPYCLAW_PORT                — 服务端口（默认: 8088）
#
# Legacy（单人化后仅兼容旧部署，账号逻辑不再被使用）:
#   HAPPYCLAW_DEFAULT_PASSWORD    — 旧版首次管理员密码。
#   HAPPYCLAW_ADMIN_USERNAME      — 旧版首次管理员用户名（默认: admin）
#   HAPPYCLAW_ADMIN_DISPLAY_NAME  — 旧版可选显示名
#
# 单人版说明：HappyClaw 现在启动即绑定本机使用者，不需要管理员账号。
# 下方旧版的密码校验 / init / credential.txt 流程暂时保留，避免与镜像
# 启动链路冲突；待后端单人化接线完成后再单独清理，不影响本次文档与交付。
#
# 首次引导（issue #502）：容器不得因弱默认密码重启循环。未设置或不合格
# 的 HAPPYCLAW_DEFAULT_PASSWORD 不再静默换成随机管理员密码，而是把向导口令
# 写到数据卷（/data/.happyclaw/happyclaw-login.txt），打开页面走设置向导。
#
# 初始化标记（issue #1866）：PostgreSQL 等外部数据库不会在数据卷生成
# happyclaw.db，仅凭 DB_FILE 判断会在每次重启重复执行 happyclaw init（管理员
# INSERT 撞 UNIQUE 约束直接崩溃）。happyclaw init 成功后写入
# /data/.happyclaw/.initialized，重启命中该标记即跳过引导直接启动。
# =============================================================================
set -euo pipefail

export HOME="${HOME:-/data}"
HAPPYCLAW_HOME="${HAPPYCLAW_HOME:-${HOME}/.happyclaw}"
export HAPPYCLAW_HOME
DB_FILE="${HAPPYCLAW_HOME}/happyclaw.db"
INIT_MARKER="${HAPPYCLAW_HOME}/.initialized"
CREDENTIAL_FILE="${HAPPYCLAW_HOME}/credential.txt"
WIZARD_FILE="${HAPPYCLAW_HOME}/happyclaw-login.txt"
ADMIN_USERNAME="${HAPPYCLAW_ADMIN_USERNAME:-admin}"
ADMIN_DISPLAY_NAME="${HAPPYCLAW_ADMIN_DISPLAY_NAME:-Admin}"
PORT="${HAPPYCLAW_PORT:-8088}"

# 与 src/happyclaw/infra/users/password.py 的 _COMMON_PASSWORDS 保持一致。
_HAPPYCLAW_COMMON_PASSWORDS="password password1 password12 password123 12345678 123456789 qwerty123 admin123 welcome1 letmein1 changeme1 happyclaw123 abc12345 iloveyou1"

# 生成随机口令（首字符字母、末字符数字，避开易混淆字符）。
happyclaw_random_password() {
    local letters='abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ'
    local digits='23456789'
    local all="${letters}${digits}" n=16 out="" i b
    b="$(od -An -N1 -tu1 /dev/urandom 2>/dev/null | tr -d '[:space:]')"
    out="${letters:$((b % ${#letters})):1}"
    for ((i = 1; i < n - 1; i++)); do
        b="$(od -An -N1 -tu1 /dev/urandom 2>/dev/null | tr -d '[:space:]')"
        out+="${all:$((b % ${#all})):1}"
    done
    b="$(od -An -N1 -tu1 /dev/urandom 2>/dev/null | tr -d '[:space:]')"
    out+="${digits:$((b % ${#digits})):1}"
    printf '%s' "$out"
}

# 校验是否满足应用侧密码策略。失败时向 stderr 输出原因，返回非零。
happyclaw_validate_password() {
    local pw="$1" lower
    if [ -z "$pw" ]; then
        echo "密码为空" >&2
        return 1
    fi
    if [ "${#pw}" -lt 8 ]; then
        echo "密码长度至少 8 位" >&2
        return 1
    fi
    if ! printf '%s' "$pw" | grep -q '[A-Za-z]'; then
        echo "密码必须同时包含字母和数字" >&2
        return 1
    fi
    if ! printf '%s' "$pw" | grep -q '[0-9]'; then
        echo "密码必须同时包含字母和数字" >&2
        return 1
    fi
    lower="$(printf '%s' "$pw" | tr 'A-Z' 'a-z')"
    case " ${_HAPPYCLAW_COMMON_PASSWORDS} " in
        *" ${lower} "*)
            echo "密码过于常见" >&2
            return 1
            ;;
    esac
    return 0
}

# 向导口令写到数据卷，并让 $HOME/happyclaw-login.txt 指向同一文件（服务端读 HOME）。
happyclaw_seed_wizard_password() {
    mkdir -p "$HAPPYCLAW_HOME" "$HOME"
    if [ ! -s "$WIZARD_FILE" ]; then
        happyclaw_random_password > "$WIZARD_FILE"
        chmod 600 "$WIZARD_FILE"
    fi
    local home_file="${HOME}/happyclaw-login.txt"
    if [ "$home_file" = "$WIZARD_FILE" ]; then
        return 0
    fi
    if [ -f "$home_file" ] && [ ! -L "$home_file" ]; then
        cp -f "$home_file" "$WIZARD_FILE"
        chmod 600 "$WIZARD_FILE"
        return 0
    fi
    ln -sfn "$WIZARD_FILE" "$home_file"
}

happyclaw_write_setup_hint() {
    local pw
    pw="$(tr -d '\n\r' < "$WIZARD_FILE")"
    cat > "$CREDENTIAL_FILE" << EOF
HappyClaw Setup Required
====================
URL:      http://<host>:${PORT}

No admin account has been created yet.
Open the dashboard and complete the setup wizard.

Wizard password: ${pw}

This password only unlocks the wizard (same value as happyclaw-login.txt).
Choose the admin username and password in the browser.
EOF
    chmod 600 "$CREDENTIAL_FILE"
}

happyclaw_write_admin_credential() {
    local password="$1"
    cat > "$CREDENTIAL_FILE" << EOF
HappyClaw Login Credential
======================
URL:      http://<host>:${PORT}
Username: ${ADMIN_USERNAME}
Password: ${password}

Please change this password after first login!
  - Via Web: avatar menu → Change password
  - Via CLI: docker exec -it <container> happyclaw user passwd --username $ADMIN_USERNAME

This file is rewritten whenever the initial password is (re)generated here.
If you changed the password inside the Web console, that password wins.
EOF
    chmod 600 "$CREDENTIAL_FILE"
}

happyclaw_start_setup_wizard() {
    echo "[entrypoint] 将启动设置向导。向导口令已写入: $WIZARD_FILE"
    echo "[entrypoint] 打开 http://<host>:${PORT} 完成初始设置。"
    happyclaw_seed_wizard_password
    happyclaw_write_setup_hint
}

happyclaw_run_init() {
    local password="$1" init_log="$2"
    happyclaw init \
        --yes \
        --admin-username "$ADMIN_USERNAME" \
        --admin-password "$password" \
        ${ADMIN_DISPLAY_NAME:+--admin-display-name "$ADMIN_DISPLAY_NAME"} \
        >"$init_log" 2>&1
}

# Docker 默认 /dev/shm 为 64MB。桌面已打进镜像时，太小的话用户一点启用，Xvnc 就会失败。
# 只提示，不阻止 HappyClaw 本身启动。conf_dir 默认 /etc/happyclaw-desktop，测试可传入临时目录。
happyclaw_warn_small_shm() {
    local conf_dir="${1:-/etc/happyclaw-desktop}"
    local bytes
    [ -d "$conf_dir" ] || return 0
    bytes="$(df -B1 --output=size /dev/shm 2>/dev/null | awk 'NR==2 {print $1}')"
    [ -n "${bytes:-}" ] || return 0
    if [ "$bytes" -lt 536870912 ]; then
        echo "[entrypoint] /dev/shm 只有 $((bytes / 1024 / 1024))MB。启用远程桌面需要约 1GB，请使用 docker run --shm-size=1g，或在 compose 中设置 shm_size: 1gb。" >&2
    fi
}

# 部分 ARM 虚拟机（部分 NAS 在 Parallels 上）会把 CPU 特性报高，OpenBLAS / onnxruntime 随后 SIGILL。
# 基线 OpenBLAS 对真 ARM 只是少用一点新指令。探测失败只写日志，服务继续启动。
happyclaw_prepare_arm_runtime() {
    local py log code
    case "$(uname -m)" in
        aarch64|arm64) ;;
        *) return 0 ;;
    esac
    if [ -z "${OPENBLAS_CORETYPE:-}" ]; then
        export OPENBLAS_CORETYPE=ARMV8
    fi
    py="/app/.venv/bin/python"
    [ -x "$py" ] || return 0
    log="$(mktemp)"
    set +e
    "$py" -c "import cv2, onnxruntime" >"$log" 2>&1
    code=$?
    set -e
    if [ "$code" -eq 132 ] || grep -qi 'illegal instruction' "$log"; then
        echo "[entrypoint] cv2/onnxruntime 在这台 CPU 上出现非法指令（退出码 ${code}）。知识库 OCR 和本地向量不可用。ARM 虚拟机上常见（issues #2190、#2301）。HappyClaw 仍会启动。" >&2
    fi
    rm -f "$log"
}

happyclaw_entrypoint_main() {
    local default_password="${HAPPYCLAW_DEFAULT_PASSWORD:-}"
    local init_log reason

    happyclaw_prepare_arm_runtime
    happyclaw_warn_small_shm

    if [ ! -f "$DB_FILE" ] && [ ! -f "$INIT_MARKER" ]; then
        echo "[entrypoint] 首次启动，正在初始化 HappyClaw..."
        mkdir -p "$HAPPYCLAW_HOME"

        if [ -n "$default_password" ] && happyclaw_validate_password "$default_password" 2>/dev/null; then
            init_log="$(mktemp)"
            if happyclaw_run_init "$default_password" "$init_log"; then
                # init 对已有管理员幂等（输出 "already exists, skipping"，见
                # cli/commands/init.py）。这种情况说明数据库早已完成引导，
                # 重写凭据文件只会写下一个从未生效的密码，故保持原文件。
                if grep -q 'already exists, skipping' "$init_log"; then
                    echo "[entrypoint] 数据库已完成引导（管理员已存在），保留现有凭据文件。"
                else
                    happyclaw_write_admin_credential "$default_password"
                    echo "[entrypoint] 凭据已保存至: $CREDENTIAL_FILE"
                fi
                rm -f "$init_log"
                touch "$INIT_MARKER"
                echo "[entrypoint] 已写入初始化标记 ${INIT_MARKER}，重启将跳过 happyclaw init。"
            elif grep -qiE 'password is too common|password too short|password must include' "$init_log"; then
                cat "$init_log" >&2 || true
                rm -f "$init_log"
                echo "[entrypoint] 指定的初始密码被应用拒绝，改为启动设置向导。"
                happyclaw_start_setup_wizard
            else
                cat "$init_log" >&2 || true
                rm -f "$init_log"
                echo "[entrypoint] 初始化失败（不是密码策略问题）。若数据目录已有文件但没有 happyclaw.db（或使用外部数据库后端），请检查卷挂载与数据库连接。" >&2
                exit 1
            fi
        else
            if [ -z "$default_password" ]; then
                echo "[entrypoint] 未设置 HAPPYCLAW_DEFAULT_PASSWORD，不自动创建管理员。"
            else
                reason="$(happyclaw_validate_password "$default_password" 2>&1 || true)"
                echo "[entrypoint] HAPPYCLAW_DEFAULT_PASSWORD 未通过密码策略（${reason:-过弱或过于常见}），不自动创建管理员。"
            fi
            happyclaw_start_setup_wizard
        fi
    fi

    if [ $# -eq 0 ]; then
        echo "[entrypoint] 正在启动 HappyClaw，端口 $PORT..."
        exec happyclaw run --host 0.0.0.0 --port "$PORT"
    fi

    if [ "$1" = "happyclaw" ]; then
        echo "[entrypoint] 执行命令: $*"
        exec "$@"
    fi

    echo "[entrypoint] 执行命令: $*"
    exec "$@"
}

# Allow tests to source helpers without starting the server.
if [ "${HAPPYCLAW_ENTRYPOINT_LIB:-}" = "1" ]; then
    return 0 2>/dev/null || exit 0
fi

happyclaw_entrypoint_main "$@"
