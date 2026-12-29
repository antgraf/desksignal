BEGIN;
CREATE TABLE IF NOT EXISTS plugin_connections (
    id INTEGER PRIMARY KEY, handle TEXT UNIQUE NOT NULL,
    plugin_id TEXT NOT NULL, generation TEXT NOT NULL, session TEXT NOT NULL, account_id TEXT NOT NULL,
    UNIQUE(plugin_id,generation,session,account_id)
);
CREATE TABLE IF NOT EXISTS plugin_messages (
    id INTEGER PRIMARY KEY, connection_id INTEGER NOT NULL REFERENCES plugin_connections ON DELETE CASCADE,
    event_id TEXT NOT NULL, conversation_id TEXT NOT NULL, sender TEXT NOT NULL, body TEXT NOT NULL,
    source TEXT NOT NULL, received_at TEXT NOT NULL, otp TEXT,
    action TEXT NOT NULL, classified_action TEXT NOT NULL, filter_source TEXT NOT NULL,
    pending_grant TEXT, UNIQUE(connection_id,event_id)
);
CREATE INDEX IF NOT EXISTS plugin_recent ON plugin_messages(connection_id,id);
CREATE TABLE IF NOT EXISTS plugin_rules (
    id INTEGER PRIMARY KEY, connection_id INTEGER NOT NULL REFERENCES plugin_connections ON DELETE CASCADE,
    sender TEXT NOT NULL COLLATE NOCASE, action TEXT NOT NULL, UNIQUE(connection_id,sender)
);
UPDATE plugin_messages SET pending_grant=NULL WHERE pending_grant IS NOT NULL;
COMMIT;
