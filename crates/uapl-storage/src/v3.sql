BEGIN IMMEDIATE;
CREATE TABLE captures(
 source INTEGER PRIMARY KEY REFERENCES source_instances,
 kind TEXT NOT NULL CHECK(kind IN ('zip','jsonl')),
 digest TEXT NOT NULL CHECK(length(digest)=64),
 bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 67108864),
 chunks INTEGER NOT NULL CHECK(chunks BETWEEN 1 AND 8),
 partial INTEGER NOT NULL CHECK(partial IN (0,1))
);
PRAGMA user_version=3;
COMMIT;
