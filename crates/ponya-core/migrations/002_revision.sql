-- Ticket 02: serialized revision counter for optimistic local commits.
INSERT OR IGNORE INTO meta (key, value) VALUES ('revision', '0');
PRAGMA user_version = 2;
