CREATE TABLE project_brain (
    id BLOB PRIMARY KEY,
    summary TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
INSERT INTO project_brain SELECT CAST(id AS BLOB), summary, updated_at FROM brain;
DROP TABLE brain;
ALTER TABLE project_brain RENAME TO brain;
PRAGMA user_version = 2;
