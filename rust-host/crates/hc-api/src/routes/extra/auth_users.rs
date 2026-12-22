//! 身份与账号：MFA / passkey / OAuth / OIDC / LDAP 状态，用户角色、邀请、用户组
//!
//! 单用户模式把多账号认证整块下线了：`api/app.py::_RETIRED_MULTI_USER_PREFIXES`
//! 对 `/auth/mfa`、`/auth/passkey`、`/auth/oauth`、`/auth/oidc`、`/auth/ldap`、
//! `/users/roles`、`/users/invites`、`/user-groups` 一律回 `404 NOT_FOUND`。
//! 仪表盘首屏仍会探测这些路径（登录页、账号安全抽屉、管理页），所以这里直接回答
//! 真实的单用户状态，而不是让每个探测变成错误横幅：
//!
//! * `status` 类接口回答“本机能不能用”：没有第二因素、没有 SSO 登录流程，恒为不可用；
//! * `config` 类接口回答“后台存了什么”：按 `sso_providers` 行原样回报（真数据）；
//! * 角色模板 / 邀请 / 用户组 / MFA 因子直接读 `user_role`、`user_invites`、
//!   `user_group`、`user_totp`、`user_webauthn_credentials`，空表就是空数组，
//!   绝不编造行。

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap};
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `sso_providers.kind` for the two providers that own a dedicated config surface.
const OIDC_KIND: &str = "oidc";
const LDAP_KIND: &str = "ldap";
/// `profile_avatars.owner_kind` values (`infra/users/profile_avatar.py` namespaces).
const AVATAR_KIND_ROLE: &str = "role";
const AVATAR_KIND_GROUP: &str = "group";
const DEFAULT_SCOPES: &str = "openid profile email";

// `infra/auth/ldap/config.py` defaults, i.e. what an installation that never saved
// LDAP settings shows in the admin form.
const LDAP_DEFAULT_USER_FILTER: &str =
    "(|(uid={username})(sAMAccountName={username})(mail={username}))";
const LDAP_DEFAULT_USERNAME_ATTRIBUTE: &str = "uid";
const LDAP_DEFAULT_EMAIL_ATTRIBUTE: &str = "mail";
const LDAP_DEFAULT_DISPLAY_NAME_ATTRIBUTE: &str = "cn";
const LDAP_DEFAULT_GROUP_ATTRIBUTE: &str = "memberOf";
const LDAP_DEFAULT_GROUP_MEMBER_ATTRIBUTE: &str = "member";
const LDAP_DEFAULT_TIMEOUT_SECONDS: i64 = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/mfa/status", get(mfa_status))
        .route("/api/auth/passkey/status", get(passkey_status))
        .route("/api/auth/oauth/status", get(oauth_status))
        .route(
            "/api/auth/oauth/providers/{provider}",
            get(oauth_provider_config),
        )
        .route("/api/auth/oidc/status", get(oidc_status))
        .route("/api/auth/oidc/config", get(oidc_config))
        .route("/api/auth/ldap/status", get(ldap_status))
        .route("/api/auth/ldap/config", get(ldap_config))
        .route("/api/users/roles", get(list_user_roles))
        .route("/api/users/invites", get(list_invites))
        .route("/api/users/{user_id}/mfa", get(user_mfa_status))
        .route("/api/user-groups", get(list_user_groups))
        .route("/api/user-groups/audience", get(user_group_audience))
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn json_array(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
}

fn string_list(raw: &str) -> Vec<String> {
    json_array(raw)
        .into_iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

/// `user_roles.py::parse_policies`: keep named, non-empty, first-wins entries.
fn policy_list(raw: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in json_array(raw) {
        let Some(object) = item.as_object() else {
            continue;
        };
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let value = object.get("value").map(text_value).unwrap_or_default();
        if name.is_empty() || value.is_empty() || out.iter().any(|(key, _)| *key == name) {
            continue;
        }
        out.push((name, value));
    }
    out
}

fn text_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `ldap/config.py::_as_text`.
fn text_field(map: &Map<String, Value>, key: &str, default: &str) -> String {
    match map.get(key) {
        Some(Value::String(text)) => text.trim().to_string(),
        _ => default.to_string(),
    }
}

/// `ldap/config.py::_as_bool`.
fn bool_field(map: &Map<String, Value>, key: &str, default: bool) -> bool {
    match map.get(key) {
        Some(Value::Bool(value)) => *value,
        _ => default,
    }
}

/// `ldap/config.py::_as_int`.
fn int_field(map: &Map<String, Value>, key: &str, default: i64) -> i64 {
    match map.get(key) {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(default),
        Some(Value::String(text)) => text.trim().parse::<i64>().unwrap_or(default),
        _ => default,
    }
}

/// `ldap/config.py::_as_groups` (comma / newline separated, or a stored array).
fn group_field(map: &Map<String, Value>, key: &str) -> Vec<String> {
    let raw: Vec<String> = match map.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .map(str::to_string)
            .collect(),
        Some(Value::String(text)) => text
            .replace(['\n', ';'], ",")
            .split(',')
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    raw.into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// `request.base_url` for the invite link the admin copies.
fn request_base_url(headers: &HeaderMap) -> String {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|host| format!("http://{host}"))
        .unwrap_or_default()
}

// ── MFA / passkey ───────────────────────────────────────────────────────────

/// Cleared factors for one account (`auth/mfa` SPEC shape, `MfaStatus` in the TS).
///
/// 读 `user_totp` / `user_webauthn_credentials` / `user_recovery_codes`，因此迁移库
/// 里真的存在的因子会照实回报；本机从不写入这些表，所以新装时全是空状态。
fn mfa_payload(conn: &Connection, user_id: i64) -> hc_core::Result<Value> {
    let has_password: Option<bool> = conn
        .query_row(
            "SELECT password_hash IS NOT NULL FROM users WHERE id = ?1",
            [user_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(has_password) = has_password else {
        return Err(hc_core::Error::new("NOT_FOUND", "user not found"));
    };

    let now = hc_core::now_secs();
    let totp: Option<(Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT verified_at, pending_expires_at FROM user_totp WHERE user_id = ?1",
            [user_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(db_err)?;
    let totp_enabled = totp.as_ref().and_then(|row| row.0).is_some();
    let totp_pending = totp
        .as_ref()
        .and_then(|row| row.1)
        .is_some_and(|expires_at| expires_at > now);

    let passkeys = {
        let mut stmt = conn
            .prepare(
                "SELECT credential_id, name, created_at, last_used_at
                 FROM user_webauthn_credentials WHERE user_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([user_id], |row| {
                Ok(json!({
                    "credential_id": row.get::<_, String>(0)?,
                    "name": row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    "created_at": row.get::<_, i64>(2)?,
                    "last_used_at": row.get::<_, Option<i64>>(3)?,
                }))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows
    };

    let recovery_remaining: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM user_recovery_codes WHERE user_id = ?1 AND used_at IS NULL",
            [user_id],
            |row| row.get(0),
        )
        .map_err(db_err)?;
    let sso_links: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM user_sso_identities WHERE user_id = ?1",
            [user_id],
            |row| row.get(0),
        )
        .map_err(db_err)?;

    let factor_count = usize::from(totp_enabled) + passkeys.len();
    Ok(json!({
        "totp": { "enabled": totp_enabled, "pending": totp_pending },
        "passkeys": passkeys,
        "recovery_codes_remaining": recovery_remaining,
        "is_last_factor": factor_count == 1,
        // 单用户账号没有口令（`users.password_hash` 恒为 NULL），没有可复验的凭据，
        // 所以本机不允许开始登记第二因素。
        "can_enroll": has_password,
        "has_password": has_password,
        "sso_linked": sso_links > 0,
        // 本宿主不保存 WebAuthn RP 设置，也没有登记接口，仪表盘据此隐藏“添加通行密钥”。
        "passkey_block": "unconfigured",
    }))
}

/// `GET /api/auth/mfa/status` — 当前账号已登记的第二因素。
pub async fn mfa_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let payload = state.db.with(|conn| mfa_payload(conn, user_id))?;
    Ok(Json(payload))
}

/// `GET /api/auth/passkey/status` — 登录页是否提供无密码通行密钥（本机没有）。
pub async fn passkey_status() -> Json<Value> {
    Json(json!({ "passwordless_login": false }))
}

/// `GET /api/users/{user_id}/mfa` — 管理面的“该账号第二因素状态”。
pub async fn user_mfa_status(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let Ok(user_id) = user_id.parse::<i64>() else {
        return Err(ApiError::code_zh("NOT_FOUND", "user not found"));
    };
    let payload = state.db.with(|conn| {
        let mut payload = mfa_payload(conn, user_id)?;
        if let Some(object) = payload.as_object_mut() {
            object.insert("user_id".to_string(), json!(user_id));
        }
        Ok(payload)
    })?;
    Ok(Json(payload))
}

// ── SSO provider 行（`sso_providers`）────────────────────────────────────────

/// One `sso_providers` row (`infra/db/repos/sso.py::SsoProviderRow` 的用到的列).
struct SsoProvider {
    enabled: bool,
    display_name: String,
    issuer: String,
    client_id: String,
    scopes: String,
    dashboard_origin: Option<String>,
    has_client_secret: bool,
    extra: Map<String, Value>,
}

fn sso_provider(conn: &Connection, kind: &str) -> hc_core::Result<Option<SsoProvider>> {
    conn.query_row(
        "SELECT enabled, display_name, issuer, client_id, scopes, dashboard_origin,
                client_secret_enc IS NOT NULL, extra
         FROM sso_providers WHERE kind = ?1",
        [kind],
        |row| {
            let extra = row
                .get::<_, Option<String>>(7)?
                .unwrap_or_else(|| "{}".to_string());
            Ok(SsoProvider {
                enabled: row.get::<_, Option<i64>>(0)?.unwrap_or(0) != 0,
                display_name: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                issuer: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                client_id: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                scopes: row
                    .get::<_, Option<String>>(4)?
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_SCOPES.to_string()),
                dashboard_origin: row.get::<_, Option<String>>(5)?,
                has_client_secret: row.get::<_, Option<i64>>(6)?.unwrap_or(0) != 0,
                extra: serde_json::from_str::<Value>(&extra)
                    .ok()
                    .and_then(|value| value.as_object().cloned())
                    .unwrap_or_default(),
            })
        },
    )
    .optional()
    .map_err(db_err)
}

/// `GET /api/auth/oauth/status` — 登录页可用的第三方登录渠道。
///
/// 本宿主没有 authorization-code 流程，所以每个渠道的 `enabled` 都是 `false`
/// （字段含义是“能不能用这里登录”，不是“后台有没有存配置”）。
pub async fn oauth_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let providers = state.db.with(|conn| {
        let mut stmt = conn
            .prepare("SELECT kind, display_name FROM sso_providers ORDER BY id ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|(kind, display_name)| {
                json!({ "kind": kind, "display_name": display_name, "enabled": false })
            })
            .collect::<Vec<_>>())
    })?;
    Ok(Json(json!({ "providers": providers })))
}

/// `GET /api/auth/oauth/providers/{provider}` — `OauthAppConfig`.
///
/// `enabled` 报告后台保存的开关；没有该 kind 的行时给默认空壳（默认关闭），
/// 仪表盘拿到的是一张可以照常渲染的空表单。
fn oauth_provider_payload(kind: &str, provider: Option<&SsoProvider>) -> Value {
    json!({
        "kind": kind,
        "enabled": provider.is_some_and(|row| row.enabled),
        "display_name": provider.map(|row| row.display_name.clone()).unwrap_or_default(),
        "client_id": provider.map(|row| row.client_id.clone()).unwrap_or_default(),
        "has_client_secret": provider.is_some_and(|row| row.has_client_secret),
        "extra": provider
            .map(|row| Value::Object(row.extra.clone()))
            .unwrap_or_else(|| json!({})),
    })
}

pub async fn oauth_provider_config(
    State(state): State<AppState>,
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let provider = state.db.with(|conn| sso_provider(conn, &kind))?;
    Ok(Json(oauth_provider_payload(&kind, provider.as_ref())))
}

/// `GET /api/auth/oidc/status` — “配置好的 OIDC 能不能接登录”；本宿主没有流程。
pub async fn oidc_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let provider = state.db.with(|conn| sso_provider(conn, OIDC_KIND))?;
    Ok(Json(json!({
        "enabled": false,
        "display_name": provider.map(|row| row.display_name).unwrap_or_default(),
    })))
}

/// `GET /api/auth/oidc/config` — `OidcConfig`（后台保存的设置，密钥永不外露）。
pub async fn oidc_config(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let provider = state.db.with(|conn| sso_provider(conn, OIDC_KIND))?;
    Ok(Json(json!({
        "enabled": provider.as_ref().is_some_and(|row| row.enabled),
        "display_name": provider.as_ref().map(|row| row.display_name.clone()).unwrap_or_default(),
        "issuer": provider.as_ref().map(|row| row.issuer.clone()).unwrap_or_default(),
        "client_id": provider.as_ref().map(|row| row.client_id.clone()).unwrap_or_default(),
        "scopes": provider
            .as_ref()
            .map(|row| row.scopes.clone())
            .unwrap_or_else(|| DEFAULT_SCOPES.to_string()),
        "dashboard_origin": provider.as_ref().and_then(|row| row.dashboard_origin.clone()),
        "has_client_secret": provider.as_ref().is_some_and(|row| row.has_client_secret),
    })))
}

// ── LDAP ────────────────────────────────────────────────────────────────────

/// `GET /api/auth/ldap/status` — 目录登录是否可用；本宿主没有 LDAP 客户端。
pub async fn ldap_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let provider = state.db.with(|conn| sso_provider(conn, LDAP_KIND))?;
    Ok(Json(json!({
        "enabled": false,
        "display_name": provider.map(|row| row.display_name).unwrap_or_default(),
    })))
}

/// `ldap/config.py::to_admin_json` — 存了的字段照实回报，其余给 Python 的同款默认值。
fn ldap_config_payload(provider: Option<&SsoProvider>) -> Value {
    let empty = Map::new();
    let extra = provider.map(|row| &row.extra).unwrap_or(&empty);
    json!({
        "enabled": provider.is_some_and(|row| row.enabled),
        "display_name": provider.map(|row| row.display_name.clone()).unwrap_or_default(),
        "server_url": text_field(extra, "server_url", ""),
        "start_tls": bool_field(extra, "start_tls", false),
        "verify_tls": bool_field(extra, "verify_tls", true),
        "bind_dn": text_field(extra, "bind_dn", ""),
        "user_base_dn": text_field(extra, "user_base_dn", ""),
        "user_filter": text_field(extra, "user_filter", LDAP_DEFAULT_USER_FILTER),
        "username_attribute": text_field(extra, "username_attribute", LDAP_DEFAULT_USERNAME_ATTRIBUTE),
        "email_attribute": text_field(extra, "email_attribute", LDAP_DEFAULT_EMAIL_ATTRIBUTE),
        "display_name_attribute": text_field(
            extra,
            "display_name_attribute",
            LDAP_DEFAULT_DISPLAY_NAME_ATTRIBUTE,
        ),
        "subject_attribute": text_field(extra, "subject_attribute", ""),
        "group_attribute": text_field(extra, "group_attribute", LDAP_DEFAULT_GROUP_ATTRIBUTE),
        "group_search": bool_field(extra, "group_search", false),
        "group_search_base": text_field(extra, "group_search_base", ""),
        "group_member_attribute": text_field(
            extra,
            "group_member_attribute",
            LDAP_DEFAULT_GROUP_MEMBER_ATTRIBUTE,
        ),
        "admin_groups": group_field(extra, "admin_groups").join(", "),
        "allowed_groups": group_field(extra, "allowed_groups").join(", "),
        "auto_provision": bool_field(extra, "auto_provision", false),
        "timeout_seconds": int_field(extra, "timeout_seconds", LDAP_DEFAULT_TIMEOUT_SECONDS),
        "has_bind_password": provider.is_some_and(|row| row.has_client_secret),
        // `LdapConfig.warnings()` 评估的是 Python 侧 LDAP 客户端的安全风险；本宿主没有
        // LDAP 实现，因此不臆造告警文案。
        "warnings": Vec::<String>::new(),
    })
}

/// `GET /api/auth/ldap/config` — `LdapConfig`（不含绑定口令）。
pub async fn ldap_config(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let provider = state.db.with(|conn| sso_provider(conn, LDAP_KIND))?;
    Ok(Json(ldap_config_payload(provider.as_ref())))
}

// ── 用户角色模板（`user_role`）──────────────────────────────────────────────

/// `GET /api/users/roles` — `UserRole[]`，排序同 `user_roles.py::list_all`。
pub async fn list_user_roles(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let roles = state.db.with(|conn| {
        let rows = {
            let mut stmt = conn
                .prepare(
                    "SELECT user_role_id, user_role_name, description, permissions, policies,
                            avatar_icon, created_at, updated_at
                     FROM user_role
                     ORDER BY CASE user_role_id WHEN 'admin' THEN 0 WHEN 'user' THEN 1 ELSE 2 END,
                              user_role_name, id",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, i64>(7)?,
                    ))
                })
                .map_err(db_err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(db_err)?;
            rows
        };

        rows.into_iter()
            .map(
                |(
                    role_id,
                    role_name,
                    description,
                    permissions,
                    policies,
                    avatar_icon,
                    created_at,
                    updated_at,
                )| {
                    let policies = policy_list(&policies);
                    let policy_value = |name: &str| {
                        policies
                            .iter()
                            .find(|(key, _)| key == name)
                            .map(|(_, value)| value.clone())
                    };
                    let builtin = matches!(role_id.as_str(), "admin" | "user");
                    let avatar_url = hc_db::avatars::url(
                        conn,
                        AVATAR_KIND_ROLE,
                        &role_id,
                        &format!("/api/users/roles/{role_id}/avatar"),
                    )?;
                    Ok(json!({
                        "user_role_id": role_id,
                        "user_role_name": role_name,
                        "description": description.filter(|text| !text.trim().is_empty()),
                        "system_role": if role_id == "admin" { "admin" } else { "user" },
                        "permissions": string_list(&permissions),
                        "policies": policies
                            .iter()
                            .map(|(name, value)| json!({ "name": name, "value": value }))
                            .collect::<Vec<_>>(),
                        "deletable": !builtin,
                        "immutable": builtin,
                        "workspace_root_dir": policy_value("workspace_root_dir")
                            .filter(|value| !value.is_empty()),
                        "token_quota": policy_value("token_quota")
                            .and_then(|value| value.parse::<i64>().ok()),
                        "max_agents": policy_value("max_agents")
                            .and_then(|value| value.parse::<i64>().ok()),
                        "created_at": created_at,
                        "updated_at": updated_at,
                        "avatar_icon": avatar_icon.filter(|icon| !icon.trim().is_empty()),
                        "avatar_url": avatar_url,
                    }))
                },
            )
            .collect()
    })?;
    Ok(Json(Value::Array(roles)))
}

// ── 邀请码（`user_invites`）─────────────────────────────────────────────────

/// `invites.py::invite_status_payload` + 仪表盘要的 `invite_path` / `invite_url`。
fn invite_payload(
    invite: (
        i64,
        String,
        Option<String>,
        i64,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
    ),
    base_url: &str,
    now: i64,
) -> Value {
    let (
        id,
        code,
        note,
        created_by,
        created_at,
        expires_at,
        used_at,
        used_by_user_id,
        revoked_at,
        role_name,
        role,
    ) = invite;
    let status = if revoked_at.is_some() {
        "revoked"
    } else if used_at.is_some() {
        "used"
    } else if expires_at <= now {
        "expired"
    } else {
        "pending"
    };
    let invite_path = format!("/invite?code={code}");
    let invite_url = format!("{base_url}{invite_path}");
    json!({
        "id": id,
        "code": code,
        "note": note,
        "created_by": created_by,
        "created_at": created_at,
        "expires_at": expires_at,
        "used_at": used_at,
        "used_by_user_id": used_by_user_id,
        "revoked_at": revoked_at,
        "status": status,
        "invite_path": invite_path,
        "invite_url": invite_url,
        "role_name": role_name,
        "role": role,
    })
}

/// `GET /api/users/invites` — `InviteRow[]`，最新在前。
pub async fn list_invites(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let base_url = request_base_url(&headers);
    let invites = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT id, code, note, created_by, created_at, expires_at, used_at,
                        used_by_user_id, revoked_at, role_name, role
                 FROM user_invites ORDER BY created_at DESC, id DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                ))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    let now = hc_core::now_secs();
    Ok(Json(Value::Array(
        invites
            .into_iter()
            .map(|row| invite_payload(row, &base_url, now))
            .collect(),
    )))
}

// ── 用户组（`user_group` / `user_group_member`）─────────────────────────────

fn group_member_ids(conn: &Connection, user_group_id: &str) -> hc_core::Result<Vec<i64>> {
    let mut stmt = conn
        .prepare(
            "SELECT user_id FROM user_group_member WHERE user_group_id = ?1 ORDER BY user_id ASC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([user_group_id], |row| row.get::<_, i64>(0))
        .map_err(db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// `GET /api/user-groups` — `UserGroup[]`。
///
/// `access`（每个渠道/存储/模型组可见性汇总）由 Python 的资源授权仓储计算，本宿主
/// 还没有对应实现，因此省略该可选字段，而不是回一堆空数组。
pub async fn list_user_groups(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let groups = state.db.with(|conn| {
        let rows = {
            let mut stmt = conn
                .prepare(
                    "SELECT g.user_group_id, g.name, g.description, g.enabled, g.avatar_icon,
                            g.created_at, g.updated_at,
                            (SELECT COUNT(*) FROM user_group_member m
                              WHERE m.user_group_id = g.user_group_id)
                     FROM user_group g ORDER BY g.name ASC, g.id ASC",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<i64>>(3)?.unwrap_or(1) != 0,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, i64>(7)?,
                    ))
                })
                .map_err(db_err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(db_err)?;
            rows
        };

        rows.into_iter()
            .map(
                |(
                    group_id,
                    name,
                    description,
                    enabled,
                    avatar_icon,
                    created_at,
                    updated_at,
                    member_count,
                )| {
                    let member_ids = group_member_ids(conn, &group_id)?;
                    let avatar_url = hc_db::avatars::url(
                        conn,
                        AVATAR_KIND_GROUP,
                        &group_id,
                        &format!("/api/user-groups/{group_id}/avatar"),
                    )?;
                    Ok(json!({
                        "user_group_id": group_id,
                        "name": name,
                        "description": description,
                        "enabled": enabled,
                        "avatar_icon": avatar_icon,
                        "avatar_url": avatar_url,
                        "member_count": member_count,
                        "member_ids": member_ids,
                        "created_at": created_at,
                        "updated_at": updated_at,
                    }))
                },
            )
            .collect()
    })?;
    Ok(Json(Value::Array(groups)))
}

/// `GET /api/user-groups/audience` — 分享受众计数（`SharingAudience`）。
pub async fn user_group_audience(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (user_count, group_count) = state.db.with(|conn| {
        let user_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM users WHERE disabled = 0", [], |row| {
                row.get(0)
            })
            .map_err(db_err)?;
        let group_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM user_group", [], |row| row.get(0))
            .map_err(db_err)?;
        Ok((user_count, group_count))
    })?;
    Ok(Json(json!({
        "user_count": user_count,
        "group_count": group_count,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn state() -> AppState {
        AppState::for_tests()
    }

    fn insert_role(state: &AppState) {
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO user_role(user_role_id, user_role_name, description, permissions,
                                           policies, created_at, updated_at)
                     VALUES ('admin', '管理员', NULL, ?1, ?2, 11, 12)",
                    rusqlite::params![
                        r#"["users","agents"]"#,
                        r#"[{"name":"token_quota","value":"5000"},
                            {"name":"workspace_root_dir","value":"/srv/work"}]"#,
                    ],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert role");
    }

    fn insert_provider(state: &AppState, kind: &str, enabled: bool, extra: &str) {
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO sso_providers(enabled, display_name, issuer, client_id, scopes,
                                               dashboard_origin, kind, extra, created_at, updated_at)
                     VALUES (?1, 'Corp SSO', 'https://idp.example', 'client-1', '',
                             'https://dash.example', ?2, ?3, 1, 1)",
                    rusqlite::params![i64::from(enabled), kind, extra],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert provider");
    }

    #[tokio::test]
    async fn mfa_status_is_empty_for_a_fresh_single_user_host() {
        let state = state();
        let payload = mfa_status(State(state)).await.expect("mfa status").0;
        assert_eq!(payload["totp"]["enabled"], json!(false));
        assert_eq!(payload["totp"]["pending"], json!(false));
        assert_eq!(payload["passkeys"], json!([]));
        assert_eq!(payload["recovery_codes_remaining"], json!(0));
        assert_eq!(payload["is_last_factor"], json!(false));
        // 单用户账号没有口令 → 也不允许登记第二因素。
        assert_eq!(payload["has_password"], json!(false));
        assert_eq!(payload["can_enroll"], json!(false));
        assert_eq!(payload["sso_linked"], json!(false));
        assert_eq!(payload["passkey_block"], json!("unconfigured"));
    }

    #[tokio::test]
    async fn mfa_status_reports_factors_that_really_exist() {
        let state = state();
        let user_id = state.owner.id;
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO user_totp(user_id, secret_enc, verified_at, created_at, updated_at)
                     VALUES (?1, X'00', 1700000000, 1, 1)",
                    [user_id],
                )
                .map_err(db_err)?;
                conn.execute(
                    "INSERT INTO user_webauthn_credentials(credential_id, user_id, public_key,
                                                           user_handle, rp_id, name, created_at)
                     VALUES ('cred-1', ?1, X'01', 'handle', 'dash.example', 'YubiKey', 5)",
                    [user_id],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert factors");
        let payload = mfa_status(State(state)).await.expect("mfa status").0;
        assert_eq!(payload["totp"]["enabled"], json!(true));
        assert_eq!(payload["passkeys"][0]["credential_id"], json!("cred-1"));
        assert_eq!(payload["passkeys"][0]["name"], json!("YubiKey"));
        // 两个因子 → 谁都不是“最后一个”。
        assert_eq!(payload["is_last_factor"], json!(false));
    }

    #[tokio::test]
    async fn passkey_status_is_off() {
        let payload = passkey_status().await.0;
        assert_eq!(payload["passwordless_login"], json!(false));
    }

    #[tokio::test]
    async fn oauth_status_lists_stored_providers_as_unavailable() {
        let state = state();
        assert_eq!(
            oauth_status(State(state.clone())).await.expect("empty").0,
            json!({ "providers": [] })
        );
        insert_provider(&state, "feishu", true, "{}");
        let payload = oauth_status(State(state)).await.expect("providers").0;
        assert_eq!(payload["providers"][0]["kind"], json!("feishu"));
        assert_eq!(payload["providers"][0]["display_name"], json!("Corp SSO"));
        assert_eq!(payload["providers"][0]["enabled"], json!(false));
    }

    #[tokio::test]
    async fn oauth_provider_config_reports_the_stored_row_or_defaults() {
        let state = state();
        let missing = oauth_provider_config(State(state.clone()), Path("github".to_string()))
            .await
            .expect("default")
            .0;
        assert_eq!(missing["kind"], json!("github"));
        assert_eq!(missing["enabled"], json!(false));
        assert_eq!(missing["client_id"], json!(""));
        assert_eq!(missing["has_client_secret"], json!(false));
        assert_eq!(missing["extra"], json!({}));

        insert_provider(&state, "feishu", true, r#"{"region":"feishu"}"#);
        let stored = oauth_provider_config(State(state), Path("feishu".to_string()))
            .await
            .expect("stored")
            .0;
        assert_eq!(stored["enabled"], json!(true));
        assert_eq!(stored["client_id"], json!("client-1"));
        assert_eq!(stored["extra"]["region"], json!("feishu"));
    }

    #[tokio::test]
    async fn oidc_status_and_config_split_availability_from_stored_settings() {
        let state = state();
        let empty = oidc_status(State(state.clone())).await.expect("status").0;
        assert_eq!(empty, json!({ "enabled": false, "display_name": "" }));

        insert_provider(&state, OIDC_KIND, true, "{}");
        let status = oidc_status(State(state.clone())).await.expect("status").0;
        // 存了配置，但本宿主没有 OIDC 流程 → 不可用。
        assert_eq!(status["enabled"], json!(false));
        assert_eq!(status["display_name"], json!("Corp SSO"));

        let config = oidc_config(State(state)).await.expect("config").0;
        assert_eq!(config["enabled"], json!(true));
        assert_eq!(config["issuer"], json!("https://idp.example"));
        assert_eq!(config["client_id"], json!("client-1"));
        // 空 scopes 回落到 Python 的默认值。
        assert_eq!(config["scopes"], json!(DEFAULT_SCOPES));
        assert_eq!(config["dashboard_origin"], json!("https://dash.example"));
        assert_eq!(config["has_client_secret"], json!(false));
    }

    #[tokio::test]
    async fn ldap_status_is_unavailable_but_config_reports_stored_fields() {
        let state = state();
        let empty = ldap_status(State(state.clone())).await.expect("status").0;
        assert_eq!(empty, json!({ "enabled": false, "display_name": "" }));

        insert_provider(
            &state,
            LDAP_KIND,
            true,
            r#"{"server_url":"ldaps://dir.example:636","verify_tls":false,
                "bind_dn":"cn=svc,dc=example","user_base_dn":"ou=people,dc=example",
                "admin_groups":["ops","cn=admins,ou=groups,dc=example"],
                "timeout_seconds":"25"}"#,
        );
        let status = ldap_status(State(state.clone())).await.expect("status").0;
        assert_eq!(status["enabled"], json!(false));
        assert_eq!(status["display_name"], json!("Corp SSO"));

        let config = ldap_config(State(state.clone())).await.expect("config").0;
        assert_eq!(config["enabled"], json!(true));
        assert_eq!(config["server_url"], json!("ldaps://dir.example:636"));
        assert_eq!(config["verify_tls"], json!(false));
        assert_eq!(config["bind_dn"], json!("cn=svc,dc=example"));
        assert_eq!(
            config["admin_groups"],
            json!("ops, cn=admins,ou=groups,dc=example")
        );
        // 存储值是字符串，Python 侧同样按 int 接收。
        assert_eq!(config["timeout_seconds"], json!(25));
        // 没存过的字段给 Python 的默认值。
        assert_eq!(
            config["user_filter"],
            json!("(|(uid={username})(sAMAccountName={username})(mail={username}))")
        );
        assert_eq!(config["username_attribute"], json!("uid"));
        assert_eq!(config["group_attribute"], json!("memberOf"));
        assert_eq!(config["warnings"], json!([]));
        assert_eq!(
            config.as_object().expect("object").len(),
            22,
            "LdapConfig 字段集不能漂移"
        );
    }

    #[tokio::test]
    async fn user_roles_read_the_template_table() {
        let state = state();
        assert_eq!(
            list_user_roles(State(state.clone()))
                .await
                .expect("empty")
                .0,
            json!([])
        );
        insert_role(&state);
        let roles = list_user_roles(State(state)).await.expect("roles").0;
        let role = &roles[0];
        assert_eq!(role["user_role_id"], json!("admin"));
        assert_eq!(role["user_role_name"], json!("管理员"));
        assert_eq!(role["system_role"], json!("admin"));
        assert_eq!(role["permissions"], json!(["users", "agents"]));
        assert_eq!(role["policies"][0]["name"], json!("token_quota"));
        assert_eq!(role["token_quota"], json!(5000));
        assert_eq!(role["workspace_root_dir"], json!("/srv/work"));
        assert_eq!(role["max_agents"], json!(null));
        // 内置模板不可删。
        assert_eq!(role["deletable"], json!(false));
        assert_eq!(role["immutable"], json!(true));
        assert_eq!(role["created_at"], json!(11));
    }

    #[tokio::test]
    async fn invites_report_status_path_and_url() {
        let state = state();
        let now = hc_core::now_secs();
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO user_invites(code, created_by, note, created_at, expires_at,
                                              role_name, role)
                     VALUES ('abc123', ?1, 'for alice', ?2, ?3, 'user', 'user')",
                    rusqlite::params![owner_id, now, now + 3600],
                )
                .map_err(db_err)?;
                conn.execute(
                    "INSERT INTO user_invites(code, created_by, created_at, expires_at)
                     VALUES ('old999', ?1, ?2, ?3)",
                    rusqlite::params![owner_id, now - 10, now - 5],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert invites");

        let headers =
            HeaderMap::from_iter([(header::HOST, HeaderValue::from_static("127.0.0.1:8088"))]);
        let invites = list_invites(State(state), headers)
            .await
            .expect("invites")
            .0;
        let rows = invites.as_array().expect("array");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["code"], json!("abc123"));
        assert_eq!(rows[0]["status"], json!("pending"));
        assert_eq!(rows[0]["role"], json!("user"));
        assert_eq!(rows[0]["invite_path"], json!("/invite?code=abc123"));
        assert_eq!(
            rows[0]["invite_url"],
            json!("http://127.0.0.1:8088/invite?code=abc123")
        );
        assert_eq!(rows[1]["status"], json!("expired"));
    }

    #[tokio::test]
    async fn user_mfa_status_is_scoped_to_the_requested_account() {
        let state = state();
        let owner = user_mfa_status(State(state.clone()), Path(state.owner.id.to_string()))
            .await
            .expect("owner")
            .0;
        assert_eq!(owner["user_id"], json!(state.owner.id));
        assert_eq!(owner["totp"]["enabled"], json!(false));

        let missing = user_mfa_status(State(state.clone()), Path("999".to_string()))
            .await
            .expect_err("missing user");
        assert_eq!(missing.code, "NOT_FOUND");
        let garbage = user_mfa_status(State(state), Path("not-a-number".to_string()))
            .await
            .expect_err("bad id");
        assert_eq!(garbage.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn user_groups_read_groups_and_membership() {
        let state = state();
        assert_eq!(
            list_user_groups(State(state.clone()))
                .await
                .expect("empty")
                .0,
            json!([])
        );
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO user_group(user_group_id, name, description, created_at, updated_at)
                     VALUES ('ops', 'Ops', '运维组', 7, 8)",
                    [],
                )
                .map_err(db_err)?;
                conn.execute(
                    "INSERT INTO user_group_member(user_group_id, user_id, created_at)
                     VALUES ('ops', ?1, 1)",
                    [owner_id],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert group");
        let groups = list_user_groups(State(state)).await.expect("groups").0;
        let group = &groups[0];
        assert_eq!(group["user_group_id"], json!("ops"));
        assert_eq!(group["name"], json!("Ops"));
        assert_eq!(group["description"], json!("运维组"));
        assert_eq!(group["enabled"], json!(true));
        assert_eq!(group["member_count"], json!(1));
        assert_eq!(group["member_ids"], json!([owner_id]));
        assert_eq!(group["avatar_url"], json!(null));
        // `access` 由 Python 的资源授权仓储产生，本宿主省略。
        assert!(group.get("access").is_none());
    }

    #[tokio::test]
    async fn user_group_audience_counts_real_rows() {
        let state = state();
        let empty = user_group_audience(State(state.clone()))
            .await
            .expect("audience")
            .0;
        assert_eq!(empty["user_count"], json!(1));
        assert_eq!(empty["group_count"], json!(0));

        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO user_group(user_group_id, name, created_at, updated_at)
                     VALUES ('g1', 'G1', 1, 1)",
                    [],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert group");
        let counted = user_group_audience(State(state)).await.expect("audience").0;
        assert_eq!(counted["group_count"], json!(1));
    }
}
