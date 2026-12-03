-- Quitar de Pendientes una película sin archivos ni historial la borra entera (prune_orphans), y con ella su marca de
-- «hay que avisar a K-Log». Este trigger deja el aviso aparte (src/klog.rs lo manda y lo borra).

CREATE TABLE sync_unlisted (
    tmdb        INTEGER PRIMARY KEY,
    updated_at  TEXT NOT NULL
);

CREATE TRIGGER items_sync_unlisted AFTER DELETE ON items
WHEN OLD.tmdb_id IS NOT NULL AND OLD.watchlist = 0 AND OLD.watchlist_dirty = 1 BEGIN
    INSERT OR REPLACE INTO sync_unlisted (tmdb, updated_at) VALUES (OLD.tmdb_id, OLD.watchlist_updated_at);
END;
