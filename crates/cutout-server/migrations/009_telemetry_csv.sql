CREATE TABLE telemetry_csv_uploads (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    received_at_ms INTEGER NOT NULL CHECK (received_at_ms >= 0),
    bytes INTEGER NOT NULL CHECK (bytes > 0 AND bytes <= 5242880),
    rows INTEGER NOT NULL CHECK (rows > 0),
    sha256 TEXT NOT NULL,
    note TEXT,
    source TEXT,
    board TEXT,
    config_crc TEXT
);
CREATE INDEX telemetry_csv_uploads_newest
    ON telemetry_csv_uploads(received_at_ms DESC, seq DESC);
PRAGMA user_version = 9;
