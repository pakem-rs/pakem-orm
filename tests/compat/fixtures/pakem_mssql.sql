-- Fixture DDL standar migrasi Pakem & skema lama untuk SQL Server 2022
IF OBJECT_ID('dbo.events', 'U') IS NULL
CREATE TABLE dbo.events (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    title NVARCHAR(255) NOT NULL,
    date_start DATE NULL,
    date_end DATE NULL,
    time_start TIME NULL,
    time_end TIME NULL,
    published_at DATETIME2 NULL,
    created_at DATETIMEOFFSET NULL,
    updated_at DATETIMEOFFSET NULL,
    deleted_at DATETIMEOFFSET NULL
);

IF OBJECT_ID('dbo.posts', 'U') IS NULL
CREATE TABLE dbo.posts (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    title NVARCHAR(255) NOT NULL,
    code CHAR(10) NULL,
    body NVARCHAR(MAX) NOT NULL,
    is_published BIT NOT NULL DEFAULT 0,
    views INT NOT NULL DEFAULT 0,
    rating FLOAT NULL,
    price DECIMAL(10, 2) NULL,
    meta NVARCHAR(MAX) NULL,
    attachment VARBINARY(MAX) NULL,
    legacy_photo IMAGE NULL,
    legacy_date DATETIME NULL,
    ext_uuid UNIQUEIDENTIFIER NULL,
    published_at DATETIME2 NULL,
    created_at DATETIMEOFFSET NULL,
    updated_at DATETIMEOFFSET NULL,
    deleted_at DATETIMEOFFSET NULL
);

IF OBJECT_ID('dbo.advertisements', 'U') IS NULL
CREATE TABLE dbo.advertisements (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    name NVARCHAR(255) NOT NULL,
    budget DECIMAL(12, 2) NOT NULL DEFAULT 0.00,
    status NVARCHAR(32) NOT NULL DEFAULT 'draft',
    active_from DATE NULL,
    active_until DATE NULL
);
