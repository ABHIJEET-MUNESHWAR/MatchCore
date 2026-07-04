//! Optional LLM-backed advisor. Enabled with the `llm` feature.
//!
//! On any error — disabled key, network failure, timeout, bad response — this
//! advisor falls back to [`HeuristicAdvisor`], so the LLM is strictly an
//! enhancement and never a hard dependency on the request path.

use std::time::Duration;

use async_trait::async_trait;

use matchcore_resilience::{retry, with_timeout, RetryPolicy};

use crate::advisor::{Advice, HeuristicAdvisor, MarketAdvisor, MarketSnapshot};

/// Configuration for the LLM advisor.
#[derive(Debug, Clone)]
pub struct LlmConfig {
    /// OpenAI-compatible chat-completions endpoint.
    pub endpoint: String,
    /// Model name.
    pub model: String,
    /// API key. An empty key disables the LLM and forces the heuristic.
    pub api_key: String,
    /// Per-request timeout.
    pub timeout: Duration,
    /// Maximum attempts before falling back.
    pub max_attempts: u32,
}

impl Default for LlmConfig {
    fn default() -> Self {
        LlmConfig {
            endpoint: "https://api.openai.com/v1/chat/completions".to_string(),
            model: "gpt-4o-mini".to_string(),
            api_key: String::new(),
            timeout: Duration::from_secs(4),
            max_attempts: 2,
        }
    }
}

/// An advisor that asks an LLM to narrate market conditions, falling back to a
/// heuristic on any failure.
pub struct LlmAdvisor {
    config: LlmConfig,
    client: reqwest::Client,
    fallback: HeuristicAdvisor,
}

impl LlmAdvisor {
    /// Build an LLM advisor with a heuristic fallback.
    #[must_use]
    pub fn new(config: LlmConfig) -> Self {
        LlmAdvisor {
            config,
            client: reqwest::Client::new(),
            fallback: HeuristicAdvisor::new(),
        }
    }

    async fn try_remote(&self, snapshot: MarketSnapshot) -> Result<String, String> {
        let prompt = format!(
            "You are a market microstructure analyst. Given best_bid={}, best_ask={}, \
             bid_depth={}, ask_depth={}, recent_trades={}, reply with one concise sentence \
             describing liquidity and order-flow pressure.",
            snapshot.best_bid,
            snapshot.best_ask,
            snapshot.bid_depth,
            snapshot.ask_depth,
            snapshot.recent_trades
        );
        let body = serde_json::json!({
            "model": self.config.model,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0.2,
        });
        let policy = RetryPolicy {
            max_attempts: self.config.max_attempts,
            ..RetryPolicy::default()
        };
        retry(
            policy,
            |_: &String| true,
            || async {
                let fut = self
                    .client
                    .post(&self.config.endpoint)
                    .bearer_auth(&self.config.api_key)
                    .json(&body)
                    .send();
                let resp = match with_timeout(self.config.timeout, fut).await {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => return Err(e.to_string()),
                    Err(_) => return Err("timeout".to_string()),
                };
                let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
                json["choices"][0]["message"]["content"]
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "missing content".to_string())
            },
        )
        .await
    }
}

#[async_trait]
impl MarketAdvisor for LlmAdvisor {
    async fn advise(&self, snapshot: MarketSnapshot) -> Advice {
        let mut base = self.fallback.advise(snapshot).await;
        if self.config.api_key.is_empty() {
            return base;
        }
        match self.try_remote(snapshot).await {
            Ok(summary) => {
                base.summary = summary;
                base
            }
            Err(err) => {
                tracing::warn!(error = %err, "LLM advisor failed; using heuristic");
                base
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_key_uses_heuristic() {
        let advisor = LlmAdvisor::new(LlmConfig::default());
        let snapshot = MarketSnapshot {
            best_bid: 100,
            best_ask: 101,
            bid_depth: 80,
            ask_depth: 20,
            recent_trades: 4,
        };
        let a = advisor.advise(snapshot).await;
        // Falls back to the deterministic heuristic.
        assert_eq!(a, HeuristicAdvisor::evaluate(snapshot));
    }

    #[tokio::test]
    async fn unreachable_endpoint_falls_back() {
        let config = LlmConfig {
            api_key: "test-key".to_string(),
            endpoint: "http://127.0.0.1:1/v1/chat/completions".to_string(),
            timeout: Duration::from_millis(50),
            max_attempts: 1,
            ..LlmConfig::default()
        };
        let advisor = LlmAdvisor::new(config);
        let snapshot = MarketSnapshot {
            best_bid: 100,
            best_ask: 101,
            bid_depth: 20,
            ask_depth: 80,
            recent_trades: 0,
        };
        let a = advisor.advise(snapshot).await;
        assert_eq!(a.summary, HeuristicAdvisor::evaluate(snapshot).summary);
    }
}
