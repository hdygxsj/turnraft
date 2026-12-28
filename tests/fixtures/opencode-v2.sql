-- Minimal upgrade fixture. Keep the v1 session, message and part tables.
ALTER TABLE project ADD COLUMN time_archived INTEGER;
CREATE TABLE session_v2(
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES project(id),
  parent_id TEXT, workspace_id TEXT, fork_session_id TEXT,
  slug TEXT, directory TEXT NOT NULL, title TEXT, version TEXT, model TEXT,
  time_created INTEGER, time_updated INTEGER, time_idle INTEGER, idle_outcome TEXT,
  time_archived INTEGER, revert TEXT
);
CREATE TABLE session_message(
  id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES session_v2(id),
  type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER,
  time_updated INTEGER, data TEXT NOT NULL, UNIQUE(session_id,seq)
);
CREATE TABLE session_part(
  message_id TEXT NOT NULL REFERENCES session_message(id),
  session_id TEXT NOT NULL REFERENCES session_v2(id), ordinal INTEGER NOT NULL,
  type TEXT NOT NULL, call_id TEXT, time_created INTEGER, time_updated INTEGER,
  data TEXT NOT NULL, PRIMARY KEY(message_id,ordinal)
);
CREATE TABLE event_sequence(aggregate_id TEXT PRIMARY KEY, seq INTEGER NOT NULL);
