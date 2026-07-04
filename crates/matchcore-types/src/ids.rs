//! Strongly-typed identifiers and quantities used throughout the exchange.

use serde::{Deserialize, Serialize};

/// A monotonic exchange-assigned order identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderId(pub u64);

impl OrderId {
    /// The raw value.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for OrderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A monotonic sequence number assigned by the single-writer sequencer.
///
/// Every accepted command and emitted event carries a `Sequence`, giving a
/// total order that makes the write-ahead log deterministically replayable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sequence(pub u64);

impl Sequence {
    /// The raw value.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }

    /// The next sequence number.
    #[must_use]
    pub const fn next(self) -> Sequence {
        Sequence(self.0 + 1)
    }
}

impl std::fmt::Display for Sequence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A client-supplied account/session identifier (opaque, non-empty).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientId(String);

impl ClientId {
    /// Create a client id, rejecting empty strings.
    #[must_use]
    pub fn new(s: impl Into<String>) -> Option<ClientId> {
        let s = s.into();
        if s.is_empty() {
            None
        } else {
            Some(ClientId(s))
        }
    }

    /// The underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ClientId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A trading pair / instrument symbol (e.g. `SOL-USDC`), non-empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Symbol(String);

impl Symbol {
    /// Create a symbol, rejecting empty strings.
    #[must_use]
    pub fn new(s: impl Into<String>) -> Option<Symbol> {
        let s = s.into();
        if s.is_empty() {
            None
        } else {
            Some(Symbol(s))
        }
    }

    /// The underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A limit price expressed in integer ticks. Matching uses only integer
/// arithmetic to stay exact and deterministic — never floating point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Price(u64);

impl Price {
    /// Create a non-zero price.
    #[must_use]
    pub const fn new(ticks: u64) -> Option<Price> {
        if ticks == 0 {
            None
        } else {
            Some(Price(ticks))
        }
    }

    /// The raw tick value.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for Price {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A base quantity in integer lots. Always strictly positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Quantity(u64);

impl Quantity {
    /// Create a non-zero quantity.
    #[must_use]
    pub const fn new(lots: u64) -> Option<Quantity> {
        if lots == 0 {
            None
        } else {
            Some(Quantity(lots))
        }
    }

    /// The raw lot value.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }

    /// Saturating subtraction, returning `None` if the result is zero.
    #[must_use]
    pub fn checked_sub(self, other: Quantity) -> Option<Quantity> {
        Quantity::new(self.0.saturating_sub(other.0))
    }

    /// The smaller of two quantities.
    #[must_use]
    pub fn min(self, other: Quantity) -> Quantity {
        Quantity(self.0.min(other.0))
    }
}

impl std::fmt::Display for Quantity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_rejects_zero() {
        assert!(Price::new(0).is_none());
        assert_eq!(Price::new(5).unwrap().value(), 5);
    }

    #[test]
    fn quantity_math() {
        let q = Quantity::new(10).unwrap();
        assert_eq!(q.checked_sub(Quantity::new(4).unwrap()).unwrap().value(), 6);
        assert!(q.checked_sub(Quantity::new(10).unwrap()).is_none());
        assert_eq!(q.min(Quantity::new(3).unwrap()).value(), 3);
    }

    #[test]
    fn ids_reject_empty() {
        assert!(ClientId::new("").is_none());
        assert!(Symbol::new("").is_none());
        assert_eq!(ClientId::new("acct").unwrap().as_str(), "acct");
    }

    #[test]
    fn sequence_next() {
        assert_eq!(Sequence(1).next(), Sequence(2));
    }

    #[test]
    fn serde_transparent() {
        let p = Price::new(42).unwrap();
        assert_eq!(serde_json::to_string(&p).unwrap(), "42");
    }
}
