-- Schema v34: connector credential leases, hitl_pending and proactive care generation.
-- All schema changes are applied idempotently by migrate.py helpers
-- (_ensure_connector_credential_lease_schema / _ensure_hitl_pending_schema /
--  _ensure_proactive_care_generation_schema); this migration advances the watermark.
UPDATE _schema_version SET version = 34;
