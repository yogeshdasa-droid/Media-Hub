-- Series. Una serie es un item con kind = 'series'; sus archivos son los episodios (files.season y files.episode).
-- Los episodios de TMDb (con o sin archivo) van en `episodes`, y lo visto de cada episodio en `episode_watches`:
-- el historial (`history`) sigue siendo solo de películas, que es lo que se manda a Letterboxd y a K-Log.

-- libraries.kind ya existía desde 001 ('movies' | 'series').
ALTER TABLE files ADD COLUMN season INTEGER;                      -- NULL en películas; 0 = especiales
ALTER TABLE files ADD COLUMN episode INTEGER;                     -- NULL = extra sin número
ALTER TABLE files ADD COLUMN episode_end INTEGER;                 -- episodio doble: S01E01E02 → 1..2

ALTER TABLE items ADD COLUMN status TEXT;                         -- TMDb: 'Ended', 'Returning Series'…
ALTER TABLE items ADD COLUMN season_count INTEGER;
ALTER TABLE items ADD COLUMN episode_total INTEGER;

CREATE TABLE episodes (
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    season     INTEGER NOT NULL,
    episode    INTEGER NOT NULL,
    title      TEXT,
    overview   TEXT,
    air_date   TEXT,
    runtime    INTEGER,
    still_url  TEXT,                                              -- ruta remota de TMDb (se sirve por kimg)
    rating     REAL,
    PRIMARY KEY (item_id, season, episode)
);

CREATE TABLE episode_watches (
    item_id     INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    season      INTEGER NOT NULL,
    episode     INTEGER NOT NULL,
    watched_at  TEXT NOT NULL,
    source      TEXT NOT NULL DEFAULT 'manual',                   -- 'manual' | 'player'
    PRIMARY KEY (item_id, season, episode)
);

CREATE INDEX files_episode ON files(item_id, season, episode);

-- K-Log solo sabe de películas: lo de Pendientes de una serie no se le manda.
DROP TRIGGER items_sync_watchlist;
CREATE TRIGGER items_sync_watchlist AFTER UPDATE OF watchlist ON items
WHEN OLD.watchlist != NEW.watchlist AND NEW.kind = 'movie' BEGIN
    UPDATE items SET watchlist_updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), watchlist_dirty = 1 WHERE id = NEW.id;
END;

DROP TRIGGER items_sync_unlisted;
CREATE TRIGGER items_sync_unlisted AFTER DELETE ON items
WHEN OLD.kind = 'movie' AND OLD.tmdb_id IS NOT NULL AND OLD.watchlist = 0 AND OLD.watchlist_dirty = 1 BEGIN
    INSERT OR REPLACE INTO sync_unlisted (tmdb, updated_at) VALUES (OLD.tmdb_id, OLD.watchlist_updated_at);
END;

DROP TRIGGER items_sync_identify;
CREATE TRIGGER items_sync_identify AFTER UPDATE OF tmdb_id ON items
WHEN OLD.tmdb_id IS NOT NEW.tmdb_id AND NEW.kind = 'movie' BEGIN
    UPDATE history SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), dirty = 1 WHERE item_id = NEW.id;
    UPDATE items SET watchlist_updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), watchlist_dirty = 1
     WHERE id = NEW.id AND NEW.watchlist = 1 AND NEW.tmdb_id IS NOT NULL;
    INSERT OR REPLACE INTO sync_unlisted (tmdb, updated_at)
    SELECT OLD.tmdb_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE OLD.tmdb_id IS NOT NULL AND OLD.watchlist = 1;
END;
