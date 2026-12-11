-- Fixture DDL standar migrasi Pakem untuk SQLite
CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    date_start DATE NULL,
    date_end DATE NULL,
    time_start TIME NULL,
    time_end TIME NULL,
    published_at DATETIME NULL,
    created_at DATETIME NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NULL,
    deleted_at DATETIME NULL
);

CREATE TABLE IF NOT EXISTS posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    is_published INTEGER NOT NULL DEFAULT 0,
    views INTEGER NOT NULL DEFAULT 0,
    rating REAL NULL,
    price NUMERIC NULL,
    meta JSON NULL,
    attachment BLOB NULL,
    published_at DATETIME NULL,
    created_at DATETIME NULL,
    updated_at DATETIME NULL,
    deleted_at DATETIME NULL
);

CREATE TABLE IF NOT EXISTS advertisements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    budget TEXT NOT NULL DEFAULT '0.00',
    status TEXT NOT NULL DEFAULT 'draft',
    active_from DATE NULL,
    active_until DATE NULL
);

CREATE TABLE IF NOT EXISTS compat_matrix (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    label TEXT NOT NULL,
    val_int INTEGER NULL,
    val_real REAL NULL,
    val_text TEXT NULL,
    val_decimal TEXT NULL,
    val_bool INTEGER NULL,
    val_date DATE NULL,
    val_datetime DATETIME NULL,
    val_time TIME NULL,
    val_json JSON NULL,
    val_blob BLOB NULL
);
