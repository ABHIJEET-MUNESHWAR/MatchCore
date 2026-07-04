//! Error taxonomy for the core: recoverable rejects vs. infrastructure faults.

use thiserror::Error;

use matchcore_types::InvalidOrder;

/// A failure at an outbound port (write-ahead log, sink, read model).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PortError {
    /// The dependency is temporarily unavailable; safe to retry.
    #[error("port unavailable: {0}")]
    Unavailable(String),
    /// The dependency timed out.
    #[error("port timed out")]
    Timeout,
    /// A non-retryable internal fault.
    #[error("port internal error: {0}")]
    Internal(String),
}

impl PortError {
    /// Whether a retry could plausibly succeed.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(self, PortError::Unavailable(_) | PortError::Timeout)
    }

    /// A stable wire code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            PortError::Unavailable(_) => "unavailable",
            PortError::Timeout => "timeout",
            PortError::Internal(_) => "internal",
        }
    }
}

/// The top-level error type of the engine.
///
/// A [`CoreError::Invalid`] is a client mistake (bad request). A
/// [`CoreError::Port`] is an infrastructure fault that must abort the command
/// so the write-ahead log never diverges from applied state.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// The submitted order was malformed.
    #[error("invalid order: {0}")]
    Invalid(#[from] InvalidOrder),
    /// An outbound dependency failed.
    #[error("port error: {0}")]
    Port(#[from] PortError),
}

impl CoreError {
    /// A stable wire code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            CoreError::Invalid(e) => e.code(),
            CoreError::Port(e) => e.code(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryability() {
        assert!(PortError::Timeout.is_retryable());
        assert!(PortError::Unavailable("x".into()).is_retryable());
        assert!(!PortError::Internal("x".into()).is_retryable());
    }

    #[test]
    fn codes() {
        assert_eq!(PortError::Timeout.code(), "timeout");
        let c: CoreError = InvalidOrder::MissingLimitPrice.into();
        assert_eq!(c.code(), "missing_limit_price");
    }
}
