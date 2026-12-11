-- Fixture DDL standar migrasi Pakem untuk MySQL 8.4 & MariaDB 11.7
CREATE TABLE IF NOT EXISTS events (
    id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    date_start DATE NULL,
    date_end DATE NULL,
    time_start TIME NULL,
    time_end TIME NULL,
    published_at DATETIME NULL,
    created_at TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NULL DEFAULT NULL ON UPDATE CURRENT_TIMESTAMP,
    deleted_at TIMESTAMP NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS posts (
    id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    body LONGTEXT NOT NULL,
    is_published TINYINT(1) NOT NULL DEFAULT 0,
    views INT UNSIGNED NOT NULL DEFAULT 0,
    rating DOUBLE NULL,
    price DECIMAL(10, 2) NULL,
    status ENUM('draft', 'published', 'archived') NOT NULL DEFAULT 'draft',
    tags SET('rust', 'orm', 'web') NULL,
    meta JSON NULL,
    attachment LONGBLOB NULL,
    uuid CHAR(36) NULL,
    published_at DATETIME(6) NULL,
    created_at TIMESTAMP NULL,
    updated_at TIMESTAMP NULL,
    deleted_at TIMESTAMP NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS advertisements (
    id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
    name VARCHAR(255) NOT NULL,
    budget DECIMAL(12, 2) NOT NULL DEFAULT 0.00,
    status ENUM('draft', 'active', 'paused') NOT NULL DEFAULT 'draft',
    active_from DATE NULL,
    active_until DATE NULL,
    release_year YEAR NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
