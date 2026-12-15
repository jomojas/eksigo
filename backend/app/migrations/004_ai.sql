-- Eksigo AI (DESIGN.md section 6): who may use it, what each request cost, and totals for everyone together. Costs are
-- whole millionths of a dollar. Never the text of a question or an answer.

CREATE TABLE ai_accounts (
    user_id     INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    ref         TEXT NOT NULL UNIQUE,  -- a random ID, the only thing about the learner the AI company gets
    tester      INTEGER NOT NULL DEFAULT 0,
    paid_since  TEXT                   -- when the paid plan started: its months are counted from this day
);

CREATE TABLE ai_requests (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id        INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    at             TEXT NOT NULL,
    feature        TEXT NOT NULL,
    paid_by        TEXT NOT NULL CHECK (paid_by IN ('plan', 'trial')),
    state          TEXT NOT NULL CHECK (state IN ('open', 'done', 'failed')),
    input_tokens   INTEGER NOT NULL DEFAULT 0,
    cached_tokens  INTEGER NOT NULL DEFAULT 0,  -- part of input_tokens
    output_tokens  INTEGER NOT NULL DEFAULT 0,
    cost           INTEGER NOT NULL             -- while open: the most it can cost
);

CREATE INDEX ai_requests_user ON ai_requests (user_id, at);

-- Everyone together, without user IDs: a deleted account's requests still count.
CREATE TABLE ai_days (
    day       TEXT NOT NULL,  -- UTC
    paid_by   TEXT NOT NULL,
    cost      INTEGER NOT NULL DEFAULT 0,
    requests  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (day, paid_by)
);

-- Messages already sent to the owner, so each is sent once.
CREATE TABLE ai_notices (
    key  TEXT PRIMARY KEY,
    at   TEXT NOT NULL
);
