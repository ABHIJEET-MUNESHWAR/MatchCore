//! An in-memory, append-only write-ahead log for tests and single-node runs.

use async_trait::async_trait;
use parking_lot::Mutex;

use matchcore_core::{JournalEntry, PortError, WriteAheadLog};

/// A thread-safe in-memory command journal.
#[derive(Debug, Default)]
pub struct MemoryWriteAheadLog {
    entries: Mutex<Vec<JournalEntry>>,
}

impl MemoryWriteAheadLog {
    /// An empty journal.
    #[must_use]
    pub fn new() -> Self {
        MemoryWriteAheadLog::default()
    }

    /// The number of entries stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.lock().len()
    }

    /// Whether the journal is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.lock().is_empty()
    }
}

#[async_trait]
impl WriteAheadLog for MemoryWriteAheadLog {
    async fn append(&self, entry: &JournalEntry) -> Result<(), PortError> {
        self.entries.lock().push(entry.clone());
        Ok(())
    }

    async fn replay(&self) -> Result<Vec<JournalEntry>, PortError> {
        Ok(self.entries.lock().clone())
    }

    async fn last_index(&self) -> Result<Option<u64>, PortError> {
        Ok(self.entries.lock().last().map(|e| e.index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matchcore_types::{Command, OrderId};

    fn entry(index: u64) -> JournalEntry {
        JournalEntry {
            index,
            command: Command::Cancel {
                order_id: OrderId(index),
            },
        }
    }

    #[tokio::test]
    async fn append_and_replay_preserve_order() {
        let wal = MemoryWriteAheadLog::new();
        assert!(wal.is_empty());
        wal.append(&entry(0)).await.unwrap();
        wal.append(&entry(1)).await.unwrap();
        assert_eq!(wal.len(), 2);
        assert_eq!(wal.last_index().await.unwrap(), Some(1));
        let replayed = wal.replay().await.unwrap();
        assert_eq!(replayed.len(), 2);
        assert_eq!(replayed[0].index, 0);
    }
}
