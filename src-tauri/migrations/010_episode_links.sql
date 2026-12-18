-- Vídeos de YouTube vinculados a episodios (p. ej. los especiales que la cadena publica en una lista
-- oficial): los que no están en disco se ven en el reproductor de YouTube de la app.
CREATE TABLE episode_links (
    item_id   INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    season    INTEGER NOT NULL,
    episode   INTEGER NOT NULL,
    youtube   TEXT NOT NULL,                                  -- id del vídeo
    title     TEXT,
    PRIMARY KEY (item_id, season, episode)
);

-- Episodios nuevos de los que ya se ha avisado (para no repetir el aviso en cada escaneo).
CREATE TABLE episode_notices (
    item_id   INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    season    INTEGER NOT NULL,
    episode   INTEGER NOT NULL,
    PRIMARY KEY (item_id, season, episode)
);
