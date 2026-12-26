CREATE TABLE project_maps (
  workspace_id TEXT PRIMARY KEY,
  content TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'manual',
  updated_at INTEGER NOT NULL DEFAULT (unixepoch())
);

PRAGMA user_version = 6;