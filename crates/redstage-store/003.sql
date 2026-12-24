CREATE TABLE runs (
  id INTEGER PRIMARY KEY,
  started INTEGER NOT NULL,
  actors INTEGER NOT NULL,
  node INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'running',
  report TEXT
);
PRAGMA user_version = 3;
