BEGIN IMMEDIATE;
CREATE TABLE source_instances(id INTEGER PRIMARY KEY, account TEXT NOT NULL, origin TEXT NOT NULL, UNIQUE(account,origin));
CREATE TABLE scan_runs(id TEXT PRIMARY KEY NOT NULL, source INTEGER NOT NULL REFERENCES source_instances, status TEXT NOT NULL CHECK(status IN ('running','partial','finished')));
CREATE TABLE scan_items(run TEXT NOT NULL REFERENCES scan_runs, locator BLOB NOT NULL, disposition TEXT NOT NULL, attempts INTEGER NOT NULL CHECK(attempts>0), PRIMARY KEY(run,locator));
CREATE TABLE objects(id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=64), size INTEGER NOT NULL CHECK(size>=0));
CREATE TABLE source_refs(source INTEGER NOT NULL REFERENCES source_instances, native_id TEXT NOT NULL, object TEXT NOT NULL REFERENCES objects, PRIMARY KEY(source,native_id,object));
PRAGMA user_version=1;
COMMIT;
