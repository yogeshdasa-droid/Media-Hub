-- Canales de YouTube: se guardan sus listas para elegir cuál ver; cada lista abierta pasa a ser un
-- podcast más (con `channel_id`), y se borra con el canal.
CREATE TABLE podcast_channels (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,                    -- @usuario o channel/UC… (lo que va tras youtube.com/)
    title        TEXT NOT NULL,
    avatar       TEXT,
    description  TEXT,
    added_at     TEXT NOT NULL DEFAULT (datetime('now')),
    refreshed_at TEXT
);

CREATE TABLE podcast_channel_lists (
    channel_id INTEGER NOT NULL REFERENCES podcast_channels(id) ON DELETE CASCADE,
    list_id    TEXT NOT NULL,
    position   INTEGER NOT NULL,
    title      TEXT NOT NULL,
    thumb      TEXT,
    videos     INTEGER,
    PRIMARY KEY (channel_id, list_id)
);

ALTER TABLE podcasts ADD COLUMN channel_id INTEGER REFERENCES podcast_channels(id) ON DELETE CASCADE;
