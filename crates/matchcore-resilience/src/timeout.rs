//! Timeout wrapper around any future.

use std::time::Duration;

use thiserror::Error;

/// Returned when an operation does not complete within its deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("operation timed out after {0:?}")]
pub struct TimeoutError(pub Duration);

/// Run `fut`, failing with [`TimeoutError`] if it exceeds `dur`.
///
/// # Errors
/// Returns `Err(TimeoutError)` if the future does not resolve in time.
pub async fn with_timeout<F, T>(dur: Duration, fut: F) -> Result<T, TimeoutError>
where
    F: std::future::Future<Output = T>,
{
    match tokio::time::timeout(dur, fut).await {
        Ok(value) => Ok(value),
        Err(_) => Err(TimeoutError(dur)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_value_within_deadline() {
        let v = with_timeout(Duration::from_secs(1), async { 7 }).await;
        assert_eq!(v, Ok(7));
    }

    #[tokio::test(start_paused = true)]
    async fn times_out() {
        let r: Result<(), _> = with_timeout(Duration::from_millis(10), async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        })
        .await;
        assert!(r.is_err());
    }
}
