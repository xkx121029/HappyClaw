-- Schema v32: agent system unification.
-- SQLite applies this through migrate/agent_system.py so a database that
-- already has a column or table still advances its version watermark.

ALTER TABLE agents ADD COLUMN capabilities_json TEXT;
ALTER TABLE agents ADD COLUMN visibility TEXT NOT NULL DEFAULT 'library';
ALTER TABLE agents ADD COLUMN origin TEXT NOT NULL DEFAULT 'manual';
ALTER TABLE agents ADD COLUMN bao_scope TEXT;

CREATE TABLE IF NOT EXISTS teams (
  team_id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL,
  name TEXT NOT NULL DEFAULT '',
  leader_agent_id TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'saved',
  origin_run_id TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  archived_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_teams_user_status
  ON teams (user_id, status, updated_at DESC);

CREATE TABLE IF NOT EXISTS team_members (
  team_id TEXT NOT NULL,
  agent_id TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'member',
  joined_at INTEGER NOT NULL,
  left_at INTEGER,
  PRIMARY KEY (team_id, agent_id)
);

CREATE INDEX IF NOT EXISTS idx_team_members_agent
  ON team_members (agent_id);

CREATE TABLE IF NOT EXISTS runs (
  run_id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL,
  scope TEXT NOT NULL DEFAULT 'global',
  project_id TEXT,
  requirement TEXT NOT NULL,
  mode TEXT NOT NULL DEFAULT 'single',
  plan_json TEXT NOT NULL DEFAULT '{}',
  team_id TEXT,
  status TEXT NOT NULL DEFAULT 'planning',
  result_text TEXT,
  error_text TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  completed_at INTEGER,
  acknowledged_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_runs_user_created
  ON runs (user_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_runs_team ON runs (team_id);

ALTER TABLE bao_tasks ADD COLUMN run_id TEXT;
ALTER TABLE bao_tasks ADD COLUMN step_role TEXT;
ALTER TABLE bao_tasks ADD COLUMN step_no INTEGER;

UPDATE agents SET kind = 'bao', bao_scope = 'team' WHERE kind = 'team';

INSERT INTO teams(
  team_id, user_id, name, leader_agent_id, status, created_at, updated_at
)
SELECT agent_id, COALESCE(user_id, 0), name, agent_id, 'saved', created_at, updated_at
FROM agents
WHERE kind = 'bao' AND bao_scope = 'team'
  AND NOT EXISTS (SELECT 1 FROM teams t WHERE t.team_id = agents.agent_id);

INSERT INTO runs(
  run_id, user_id, scope, project_id, requirement, mode, plan_json, team_id,
  status, result_text, error_text, created_at, updated_at, completed_at,
  acknowledged_at
)
SELECT id, user_id, 'global', NULL, task_text, 'single', route_reason_json, NULL,
  CASE status
    WHEN 'running' THEN 'running'
    WHEN 'awaiting' THEN 'awaiting'
    WHEN 'done' THEN 'done'
    WHEN 'failed' THEN 'failed'
    ELSE 'running'
  END,
  result_text, error_text, created_at, updated_at, completed_at, acknowledged_at
FROM bao_tasks
WHERE NOT EXISTS (SELECT 1 FROM runs r WHERE r.run_id = bao_tasks.id);

UPDATE bao_tasks SET run_id = id WHERE run_id IS NULL;

UPDATE agents
SET capabilities_json = '{"domains":[],"tools":[],"skills":[],"model_tier":"standard","io":{}}'
WHERE capabilities_json IS NULL;

UPDATE _schema_version SET version = 32;
