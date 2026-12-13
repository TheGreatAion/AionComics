CREATE TABLE IF NOT EXISTS reports (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  token TEXT NOT NULL,
  created INTEGER NOT NULL,
  updated INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'new',
  version TEXT,
  kind TEXT,
  title TEXT,
  app TEXT,
  sender TEXT NOT NULL,
  body TEXT NOT NULL,
  -- When the maintainer last read it.
  seen INTEGER NOT NULL DEFAULT 0,
  -- When its files were removed, long after it was done (0: still kept).
  cleared INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS reports_sender ON reports (sender, created);
CREATE INDEX IF NOT EXISTS reports_created ON reports (created);

CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  report INTEGER NOT NULL REFERENCES reports (id) ON DELETE CASCADE,
  author TEXT NOT NULL,
  text TEXT NOT NULL,
  files TEXT NOT NULL DEFAULT '[]',
  at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS messages_report ON messages (report, at);

