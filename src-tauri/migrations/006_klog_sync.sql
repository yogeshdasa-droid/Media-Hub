-- Sincronización con K-Log (src/klog.rs). Cada visionado tiene un uid que no se reutiliza, y lo que cambia queda
-- marcado (dirty) con su hora (updated_at, ISO en UTC) hasta que se manda. Lo borrado deja una marca en
-- sync_deleted, pero solo si K-Log ya lo conocía (synced). Lo hacen los triggers, así vale para todo el programa.
-- Lo que ya había lleva la hora 1970: en la primera sincronización manda lo que tenga K-Log.

ALTER TABLE history ADD COLUMN uid TEXT;
ALTER TABLE history ADD COLUMN updated_at TEXT NOT NULL DEFAULT '1970-01-01T00:00:00.000Z';
ALTER TABLE history ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE history ADD COLUMN synced INTEGER NOT NULL DEFAULT 0;
UPDATE history SET uid = lower(hex(randomblob(16)));
CREATE UNIQUE INDEX history_uid ON history(uid);

ALTER TABLE items ADD COLUMN watchlist_updated_at TEXT NOT NULL DEFAULT '1970-01-01T00:00:00.000Z';
ALTER TABLE items ADD COLUMN watchlist_dirty INTEGER NOT NULL DEFAULT 0;

CREATE TABLE sync_deleted (
    uid         TEXT PRIMARY KEY,
    deleted_at  TEXT NOT NULL
);

CREATE TRIGGER history_sync_insert AFTER INSERT ON history BEGIN
    UPDATE history SET uid = COALESCE(NEW.uid, lower(hex(randomblob(16)))),
                       updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), dirty = 1
     WHERE id = NEW.id;
END;

CREATE TRIGGER history_sync_update AFTER UPDATE OF watched_at, rating, item_id ON history BEGIN
    UPDATE history SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), dirty = 1 WHERE id = NEW.id;
END;

CREATE TRIGGER history_sync_delete AFTER DELETE ON history WHEN OLD.synced = 1 BEGIN
    INSERT OR REPLACE INTO sync_deleted (uid, deleted_at) VALUES (OLD.uid, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER items_sync_watchlist AFTER UPDATE OF watchlist ON items WHEN OLD.watchlist != NEW.watchlist BEGIN
    UPDATE items SET watchlist_updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), watchlist_dirty = 1 WHERE id = NEW.id;
END;
