-- Corregir la película de una ficha («Identificar») le cambia el tmdb_id sin tocar su historial: sin esto, K-Log no se
-- enteraba y seguía con la película equivocada. Ahora sus visionados se vuelven a mandar (con la película nueva), y la
-- vieja se quita de Pendientes allí si estaba.

CREATE TRIGGER items_sync_identify AFTER UPDATE OF tmdb_id ON items
WHEN OLD.tmdb_id IS NOT NEW.tmdb_id BEGIN
    UPDATE history SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), dirty = 1 WHERE item_id = NEW.id;
    UPDATE items SET watchlist_updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), watchlist_dirty = 1
     WHERE id = NEW.id AND NEW.watchlist = 1 AND NEW.tmdb_id IS NOT NULL;
    INSERT OR REPLACE INTO sync_unlisted (tmdb, updated_at)
    SELECT OLD.tmdb_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE OLD.tmdb_id IS NOT NULL AND OLD.watchlist = 1;
END;
