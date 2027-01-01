-- Ponya local history, schema v1. IDs are allocated by SQLite and never reused.
PRAGMA foreign_keys = ON;

CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    default_dir TEXT NOT NULL CHECK (length(default_dir) > 0)
);

CREATE TABLE tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    title TEXT NOT NULL,
    title_origin_seq INTEGER,
    title_origin_at INTEGER,
    dir TEXT NOT NULL,
    preset_id TEXT NOT NULL,
    next_seq INTEGER NOT NULL DEFAULT 1 CHECK (next_seq >= 1),
    omitted_through INTEGER NOT NULL DEFAULT 0 CHECK (omitted_through >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE bindings (
    task_id INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    adapter TEXT NOT NULL,
    transport TEXT NOT NULL CHECK (transport IN ('acp', 'structured_cli')),
    executable TEXT NOT NULL,
    args_json TEXT NOT NULL,
    version TEXT NOT NULL,
    account TEXT,
    session_id TEXT,
    session_key TEXT UNIQUE,
    CHECK ((session_id IS NULL) = (session_key IS NULL))
);

CREATE TABLE turns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    number INTEGER NOT NULL CHECK (number >= 1),
    submission TEXT NOT NULL UNIQUE,
    execution_id TEXT,
    stop_requested_at INTEGER,
    state TEXT NOT NULL CHECK (state IN ('running','waiting-on-you','stopping','completed','failed','killed','interrupted','unknown')),
    started_at INTEGER NOT NULL,
    last_live_at INTEGER NOT NULL,
    ended_at INTEGER,
    elapsed_ms INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_ms >= 0),
    partial INTEGER NOT NULL DEFAULT 0 CHECK (partial IN (0,1)),
    model TEXT,
    effort TEXT,
    policy TEXT,
    current TEXT,
    current_origin_seq INTEGER,
    current_origin_at INTEGER,
    final_text TEXT,
    final_origin_seq INTEGER,
    final_origin_at INTEGER,
    failure TEXT,
    failure_origin_seq INTEGER,
    failure_origin_at INTEGER,
    evidence_json TEXT NOT NULL DEFAULT '{}',
    evidence_origin_seq INTEGER,
    evidence_origin_at INTEGER,
    UNIQUE(task_id, number),
    UNIQUE(task_id, id)
);

CREATE UNIQUE INDEX one_unresolved_turn ON turns(task_id)
    WHERE state IN ('running','waiting-on-you','stopping','unknown');

CREATE TABLE requests (
    turn_id INTEGER NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('permission','question')),
    reason TEXT NOT NULL,
    origin_seq INTEGER,
    origin_at INTEGER,
    PRIMARY KEY (turn_id, key)
);

CREATE TABLE events (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK (seq >= 1),
    turn_id INTEGER NOT NULL,
    at INTEGER NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('core','user','acp','stdout','stderr')),
    kind TEXT NOT NULL CHECK (kind IN ('prompt','output','tool','request','usage','state','diagnostic')),
    text TEXT NOT NULL,
    truncated INTEGER NOT NULL DEFAULT 0 CHECK (truncated IN (0,1)),
    PRIMARY KEY (task_id, seq),
    FOREIGN KEY (task_id, turn_id) REFERENCES turns(task_id, id) ON DELETE CASCADE
);

CREATE TABLE usage (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    scope_id TEXT NOT NULL,
    metric TEXT NOT NULL,
    unit TEXT NOT NULL,
    basis TEXT NOT NULL,
    source TEXT NOT NULL,
    amount TEXT NOT NULL,
    observed_seq INTEGER NOT NULL CHECK (observed_seq >= 1),
    partial INTEGER NOT NULL DEFAULT 0 CHECK (partial IN (0,1)),
    PRIMARY KEY (task_id, scope, scope_id, metric, unit, basis, source)
);

CREATE TABLE retention (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    content_bytes INTEGER NOT NULL CHECK (content_bytes > 0),
    days INTEGER NOT NULL CHECK (days > 0)
);

INSERT INTO retention (id, content_bytes, days) VALUES (1, 104857600, 30);
INSERT INTO meta (key, value) VALUES ('schema_version', '1');
PRAGMA user_version = 1;
