CREATE TABLE identities (
  id TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL,
  role TEXT NOT NULL,
  label TEXT NOT NULL,
  identifier TEXT NOT NULL,
  credentials_json TEXT NOT NULL DEFAULT '{}',
  session_json TEXT NOT NULL DEFAULT '{}',
  expires_at INTEGER,
  status TEXT NOT NULL DEFAULT 'pending',
  last_error TEXT,
  last_auth_at INTEGER,
  created_at INTEGER NOT NULL DEFAULT (unixepoch()),
  UNIQUE(workspace_id, identifier)
);
CREATE INDEX idx_identities_workspace_role ON identities(workspace_id, role);

CREATE TABLE auth_recipes (
  workspace_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  strategy TEXT NOT NULL DEFAULT 'custom',
  recipe_json TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'manual',
  updated_at INTEGER NOT NULL DEFAULT (unixepoch())
);

PRAGMA user_version = 5;
