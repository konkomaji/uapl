BEGIN IMMEDIATE;
CREATE TABLE transcript_index(
 source INTEGER PRIMARY KEY REFERENCES captures,
 version INTEGER NOT NULL,
 report TEXT NOT NULL
);
CREATE TABLE messages(
 id INTEGER PRIMARY KEY,
 source INTEGER NOT NULL REFERENCES transcript_index ON DELETE CASCADE,
 entry INTEGER NOT NULL,
 conversation INTEGER NOT NULL,
 seq INTEGER NOT NULL,
 role TEXT NOT NULL CHECK(role IN ('user','assistant')),
 session TEXT, native TEXT, parent TEXT,
 fingerprint TEXT NOT NULL,
 preview BLOB NOT NULL,
 UNIQUE(source,entry,conversation,seq)
);
CREATE INDEX message_identity ON messages(session,native);
CREATE VIRTUAL TABLE terms USING fts5(tokens,content='',contentless_delete=1);
PRAGMA user_version=4;
COMMIT;
