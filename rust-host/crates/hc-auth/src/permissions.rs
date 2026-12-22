//! Module permission catalog (`infra/users/permissions.py::PERMISSIONS`).
//!
//! Single-user mode does not enforce these bits: `OwnerIdentityService` grants
//! the local owner every permission so dashboard feature flags stay on. The
//! catalog is kept verbatim so a future multi-user host compares the same keys.

/// Every permission key, in the order the Python catalog lists them.
pub const ALL: &[&str] = &[
    "experts",
    "tasks",
    "token_usage",
    "skills",
    "skill_builtin",
    "skill_market",
    "subagents",
    "tools",
    "agent_plugins",
    "mbti",
    "memory",
    "channels",
    "connectors",
    "connector_enabled",
    "connector_builtin",
    "connector_custom",
    "skill_packages",
    "knowledge_bases",
    "bridge",
    "terminal",
    "browser",
    "desktop",
    "mobile",
    "users",
    "user_roles",
    "user_groups",
    "sso",
    "sso_feishu",
    "sso_wecom",
    "sso_dingtalk",
    "sso_oidc",
    "sso_ldap",
    "providers",
    "ollama_models",
    "onnx_models",
    "storage_backends",
    "plugins",
    "plugin_market",
    "security",
    "security_hitl",
    "security_filesystem",
    "security_pii",
    "security_tool_guard",
    "security_skill_scan",
    "admin_console",
    "envs",
    "search",
    "knowledge_settings",
    "model_generation",
    "model_decision",
    "voice",
    "observability",
    "backup",
    "tls",
    "update",
    "captcha",
];

/// `sorted(PERMISSIONS)` — the value stored on the owner's `User` object.
pub fn all_sorted() -> Vec<&'static str> {
    let mut keys = ALL.to_vec();
    keys.sort_unstable();
    keys
}

/// Single-user: the local owner holds every module permission.
pub fn owner_has(_permission: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_sorted_and_unique() {
        let sorted = all_sorted();
        let mut deduped = sorted.clone();
        deduped.dedup();
        assert_eq!(sorted, deduped, "permission keys contain duplicates");
        assert!(sorted.contains(&"search"));
        assert!(sorted.contains(&"captcha"));
        assert_eq!(ALL.len(), 56);
    }
}
