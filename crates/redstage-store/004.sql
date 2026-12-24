CREATE TABLE workspaces (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  root_dir TEXT NOT NULL,
  compose_project TEXT NOT NULL,
  db_container TEXT NOT NULL DEFAULT '',
  targets_json TEXT NOT NULL DEFAULT '{}',
  allowlist_json TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL DEFAULT (unixepoch())
);
PRAGMA user_version = 4;
