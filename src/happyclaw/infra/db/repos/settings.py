"""Settings KV store — lightweight key/value pairs backed by SQLite."""

from __future__ import annotations

from happyclaw.infra.db.pool import DatabasePool
from happyclaw.infra.db.repos.secrets import put_secret


class SettingsRepo:
    _KEY_ACTIVE_MODEL = "active_model"

    def __init__(self, db: DatabasePool):
        self._db = db

    def get(self, key: str) -> str | None:
        with self._db.connect() as conn:
            r = conn.execute("SELECT value FROM settings WHERE key = ?", (key,)).fetchone()
        return r["value"] if r else None

    def set(self, key: str, value: str) -> None:
        self.set_many({key: value})

    def set_many(
        self, values: dict[str, str], *, sealed_secrets: dict[str, bytes] | None = None
    ) -> None:
        with self._db.transaction() as conn:
            conn.executemany(
                "INSERT INTO settings(key, value) VALUES(?, ?)"
                " ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                list(values.items()),
            )
            if sealed_secrets:
                for key, value in sealed_secrets.items():
                    put_secret(conn, key, value)

    def delete(self, key: str) -> None:
        with self._db.transaction() as conn:
            conn.execute("DELETE FROM settings WHERE key = ?", (key,))

    def list_prefix(self, prefix: str) -> dict[str, str]:
        """Return every key/value whose key starts with *prefix*.

        ``%`` and ``_`` inside the prefix are escaped so a caller can use a
        literal dotted namespace (``plugins.backend``) safely.
        """

        escaped = (
            str(prefix)
            .replace("\\", "\\\\")
            .replace("%", "\\%")
            .replace("_", "\\_")
        )
        with self._db.connect() as conn:
            rows = conn.execute(
                "SELECT key, value FROM settings WHERE key LIKE ? ESCAPE '\\'",
                (f"{escaped}%",),
            ).fetchall()
        return {str(row["key"]): str(row["value"]) for row in rows}

    def get_active_model(self) -> tuple[str, str]:
        """Return (provider_name, model_id); empty strings if not set."""
        raw = self.get(self._KEY_ACTIVE_MODEL) or ""
        name, _, model = raw.partition("/")
        return name, model

    def set_active_model(self, provider_name: str, model_id: str) -> None:
        self.set(self._KEY_ACTIVE_MODEL, f"{provider_name}/{model_id}")
