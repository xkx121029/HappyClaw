# Security Policy

## Supported versions

| Version | Supported |
|---------|-----------|
| latest release on `main` | ✅ |
| older releases | best effort |

## Reporting a vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

- **GitHub Security Advisory:** [Create advisory](https://github.com/xkx121029/HappyClaw/security/advisories/new)
- **Email:** jubaoliang@gmail.com

We aim to acknowledge reports within **3 business days** and provide a fix timeline within **7 business days** for confirmed issues.

## Scope

HappyClaw is a single-user workspace bound to the local owner. There is no
login, JWT secret, or administrator password to rotate. You are responsible for:

- Securing the host and network exposure of `happyclaw run`
- Protecting `~/.happyclaw/` — the database, `config.json`, `env`, and `secrets/`
- Reviewing tool guard rules under `~/.happyclaw/security/tool_guard/`
- Protecting LLM API keys and IM channel credentials

See [docs/configuration.md](docs/configuration.md) for deployment hardening guidance.
