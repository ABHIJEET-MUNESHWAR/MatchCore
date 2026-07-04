-- MatchCore write-ahead log schema.
--
-- The command journal is RANGE-partitioned on `index` so archived segments can
-- be detached without locking the hot tail. Each command is stored as JSONB,
-- making the log self-describing and replayable by `PgWriteAheadLog`.

CREATE TABLE IF NOT EXISTS wal_journal (
    index      BIGINT      NOT NULL,
    command    JSONB       NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (index)
) PARTITION BY RANGE (index);

-- Initial partitions. New partitions are created as the journal grows
-- (e.g. by a scheduled maintenance job). Each spans 1,000,000 commands.
CREATE TABLE IF NOT EXISTS wal_journal_p0
    PARTITION OF wal_journal FOR VALUES FROM (0) TO (1000000);

CREATE TABLE IF NOT EXISTS wal_journal_p1
    PARTITION OF wal_journal FOR VALUES FROM (1000000) TO (2000000);

CREATE TABLE IF NOT EXISTS wal_journal_p2
    PARTITION OF wal_journal FOR VALUES FROM (2000000) TO (3000000);

-- Time-ordered scans within a partition.
CREATE INDEX IF NOT EXISTS wal_journal_p0_created_at ON wal_journal_p0 (created_at);
CREATE INDEX IF NOT EXISTS wal_journal_p1_created_at ON wal_journal_p1 (created_at);
CREATE INDEX IF NOT EXISTS wal_journal_p2_created_at ON wal_journal_p2 (created_at);
