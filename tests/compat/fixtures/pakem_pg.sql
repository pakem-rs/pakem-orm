-- Fixture DDL standar migrasi Pakem untuk PostgreSQL 17
CREATE TABLE IF NOT EXISTS events (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    date_start DATE NULL,
    date_end DATE NULL,
    time_start TIME NULL,
    time_end TIME NULL,
    published_at TIMESTAMP(0) WITHOUT TIME ZONE NULL,
    created_at TIMESTAMPTZ NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NULL,
    deleted_at TIMESTAMPTZ NULL
);

CREATE TABLE IF NOT EXISTS posts (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    body TEXT NOT NULL,
    is_published BOOLEAN NOT NULL DEFAULT FALSE,
    views INTEGER NOT NULL DEFAULT 0,
    small_rank SMALLINT NULL,
    rating DOUBLE PRECISION NULL,
    price NUMERIC(10, 2) NULL,
    status VARCHAR(32) NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'archived')),
    meta JSONB NULL,
    attachment BYTEA NULL,
    ext_uuid UUID NULL,
    client_ip INET NULL,
    published_at TIMESTAMP(6) WITHOUT TIME ZONE NULL,
    created_at TIMESTAMPTZ NULL,
    updated_at TIMESTAMPTZ NULL,
    deleted_at TIMESTAMPTZ NULL
);

CREATE TABLE IF NOT EXISTS advertisements (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(255) NOT NULL,
    budget NUMERIC(12, 2) NOT NULL DEFAULT 0.00,
    status VARCHAR(32) NOT NULL DEFAULT 'draft',
    active_from DATE NULL,
    active_until DATE NULL
);
