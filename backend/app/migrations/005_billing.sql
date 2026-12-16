-- Paying for Eksigo AI through Stripe (DESIGN.md section 6). What Stripe last said about each account's subscription;
-- users.plan follows it. Never a card, an address or an e-mail: those stay at Stripe.

CREATE TABLE subscriptions (
    user_id       INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    live          INTEGER NOT NULL,  -- 0: bought in Stripe's test mode, with pretend money
    customer      TEXT,
    checkout      TEXT,              -- the payment page opened last, until it is paid or closed
    subscription  TEXT UNIQUE,
    status        TEXT,              -- Stripe's word: active, past_due, canceled …
    interval      TEXT,              -- month or year
    paid_until    TEXT,
    renews        INTEGER NOT NULL DEFAULT 1
);
