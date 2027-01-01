-- Ticket 06: durable delivery state is separate from the execution state.
ALTER TABLE turns ADD COLUMN delivery TEXT NOT NULL DEFAULT 'uncertain'
    CHECK (delivery IN ('sent', 'definitely_failed', 'uncertain'));
PRAGMA user_version = 3;
