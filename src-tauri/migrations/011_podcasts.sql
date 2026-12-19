-- Podcasts que acompañan a una serie o película (p. ej. el podcast oficial que la cadena publica en una
-- lista de YouTube). Solo se guardan los datos de cada vídeo: se ven en el reproductor de YouTube de la
-- app, no se descarga nada.
CREATE TABLE podcasts (
    id           INTEGER PRIMARY KEY,
    list_id      TEXT NOT NULL UNIQUE,                    -- id de la lista de YouTube
    title        TEXT NOT NULL,
    author       TEXT,
    description  TEXT,
    cover        TEXT,
    item_id      INTEGER REFERENCES items(id) ON DELETE SET NULL,  -- la serie o película a la que acompaña
    added_at     TEXT NOT NULL DEFAULT (datetime('now')),
    refreshed_at TEXT
);

CREATE TABLE podcast_episodes (
    podcast_id  INTEGER NOT NULL REFERENCES podcasts(id) ON DELETE CASCADE,
    video_id    TEXT NOT NULL,
    position    INTEGER NOT NULL,
    title       TEXT NOT NULL,
    description TEXT,
    published   TEXT,
    duration    INTEGER,                                  -- segundos
    progress    INTEGER NOT NULL DEFAULT 0,               -- segundos vistos (para continuar)
    watched_at  TEXT,
    is_new      INTEGER NOT NULL DEFAULT 0,               -- apareció al actualizar y aún no se ha visto
    PRIMARY KEY (podcast_id, video_id)
);
