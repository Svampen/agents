//! Price table: Anthropic API list prices per million tokens, loaded
//! from `pricing.toml` (embedded default, overridable with `--pricing`).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use skein_harness::claude::Usage;

const DEFAULT_TOML: &str = include_str!("../pricing.toml");

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Rate {
    pub input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    pub output: f64,
    /// Rates for requests whose prompt exceeds `above` tokens.
    #[serde(default)]
    pub long_context: Option<LongContext>,
}

/// Long-context tier: applies when a single request's prompt (input +
/// cache reads + cache writes) is strictly over `above` tokens.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct LongContext {
    pub above: u64,
    pub input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    pub output: f64,
}

impl Rate {
    /// The rate that applies to one request with this prompt size.
    pub fn for_prompt(&self, prompt_tokens: u64) -> Rate {
        match self.long_context {
            Some(l) if prompt_tokens > l.above => Rate {
                input: l.input,
                cache_write_5m: l.cache_write_5m,
                cache_write_1h: l.cache_write_1h,
                cache_read: l.cache_read,
                output: l.output,
                long_context: None,
            },
            _ => Rate {
                long_context: None,
                ..*self
            },
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Pricing {
    pub models: BTreeMap<String, Rate>,
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
}

impl Pricing {
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let text = match path {
            Some(p) => std::fs::read_to_string(p)
                .with_context(|| format!("read pricing file {}", p.display()))?,
            None => DEFAULT_TOML.to_owned(),
        };
        toml::from_str(&text).context("parse pricing toml")
    }

    /// Canonical key for a model id as any harness reports it.
    pub fn normalize(model: &str) -> String {
        let mut key = model.trim().to_ascii_lowercase().replace('.', "-");
        // Strip a provider prefix ("github-copilot/claude-opus-5").
        if let Some(idx) = key.rfind('/') {
            key = key[idx + 1..].to_owned();
        }
        // Strip a trailing -YYYYMMDD snapshot suffix.
        if key.len() > 9 {
            let (head, tail) = key.split_at(key.len() - 9);
            if tail.starts_with('-') && tail[1..].chars().all(|c| c.is_ascii_digit()) {
                key = head.to_owned();
            }
        }
        key
    }

    /// Resolve an alias ("opus") or model id to a canonical key that has
    /// a rate. `None` when nothing matches.
    pub fn resolve(&self, name: &str) -> Option<String> {
        let direct = Self::normalize(name);
        if self.models.contains_key(&direct) {
            return Some(direct);
        }
        let via_alias = self.aliases.get(&name.to_ascii_lowercase())?;
        let key = Self::normalize(via_alias);
        self.models.contains_key(&key).then_some(key)
    }

    pub fn rate(&self, model: &str) -> Option<Rate> {
        self.models.get(&Self::normalize(model)).copied()
    }

    /// USD for a Claude Code usage block under `model`'s rate. `None`
    /// when the model has no rate.
    pub fn usd_claude(&self, model: &str, u: &Usage) -> Option<f64> {
        let r = self.rate(model)?;
        Some(usd_for(&r, u))
    }

    /// Like `usd_claude` but always at the base tier, for aggregated
    /// usage where per-request prompt size is unknown.
    pub fn usd_claude_base(&self, model: &str, u: &Usage) -> Option<f64> {
        let r = self.rate(model)?;
        Some(usd_with(&r.for_prompt(0), u))
    }

    /// USD for opencode-style tokens (no 1h/5m split; writes at 5m), always
    /// at the base tier (aggregated tokens).
    pub fn usd_tokens_base(
        &self,
        model: &str,
        input: u64,
        cache_write: u64,
        cache_read: u64,
        output: u64,
    ) -> Option<f64> {
        let r = self.rate(model)?.for_prompt(0);
        Some(tokens_usd(&r, input, cache_write, cache_read, output))
    }

    /// USD for opencode-style tokens of one request: picks the
    /// long-context tier from the request's own prompt size.
    pub fn usd_tokens(
        &self,
        model: &str,
        input: u64,
        cache_write: u64,
        cache_read: u64,
        output: u64,
    ) -> Option<f64> {
        let r = self
            .rate(model)?
            .for_prompt(input + cache_read + cache_write);
        Some(tokens_usd(&r, input, cache_write, cache_read, output))
    }
}

fn tokens_usd(r: &Rate, input: u64, cache_write: u64, cache_read: u64, output: u64) -> f64 {
    (input as f64 * r.input
        + cache_write as f64 * r.cache_write_5m
        + cache_read as f64 * r.cache_read
        + output as f64 * r.output)
        / 1_000_000.0
}

/// USD for one request's usage; picks the long-context tier from the
/// request's own prompt size.
pub fn usd_for(r: &Rate, u: &Usage) -> f64 {
    let writes = u
        .cache_creation
        .max(u.cache_creation_1h + u.cache_creation_5m);
    usd_with(&r.for_prompt(u.input + u.cache_read + writes), u)
}

fn usd_with(r: &Rate, u: &Usage) -> f64 {
    // Claude reports the TTL split when it applies; otherwise price all
    // cache writes at the 5m rate.
    let (w1h, w5m) = if u.cache_creation_1h + u.cache_creation_5m > 0 {
        (u.cache_creation_1h, u.cache_creation_5m)
    } else {
        (0, u.cache_creation)
    };
    (u.input as f64 * r.input
        + w1h as f64 * r.cache_write_1h
        + w5m as f64 * r.cache_write_5m
        + u.cache_read as f64 * r.cache_read
        + u.output as f64 * r.output)
        / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_table_parses_and_normalizes() {
        let p = Pricing::load(None).unwrap();
        assert!(p.rate("claude-fable-5-1").is_some());
        assert!(p.rate("claude-haiku-4.5").is_some());
        assert!(p.rate("github-copilot/claude-opus-5").is_some());
        assert!(p.rate("claude-sonnet-4-5-20250929").is_some());
        assert!(p.rate("qwen3.8-27b").is_none());
        assert_eq!(p.resolve("opus").as_deref(), Some("claude-opus-5-5"));
        assert_eq!(p.resolve("nope"), None);
    }

    #[test]
    fn five_five_models_and_aliases_are_priced() {
        let p = Pricing::load(None).unwrap();
        assert_eq!(p.resolve("opus").as_deref(), Some("claude-opus-5-5"));
        assert_eq!(p.resolve("sonnet").as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(
            p.resolve("claude-opus-5-5").as_deref(),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            p.resolve("claude-sonnet-5-5").as_deref(),
            Some("claude-sonnet-5-5")
        );
        let cache_read = Usage {
            cache_read: 1_000_000,
            ..Default::default()
        };
        assert!((p.usd_claude("claude-opus-5-5", &cache_read).unwrap() - 0.20).abs() < 1e-9);
        assert!((p.usd_claude("claude-sonnet-5-5", &cache_read).unwrap() - 0.10).abs() < 1e-9);
        let output = Usage {
            output: 1_000_000,
            ..Default::default()
        };
        assert!((p.usd_claude("claude-opus-5-5", &output).unwrap() - 20.0).abs() < 1e-9);
        assert!((p.usd_claude("claude-sonnet-5-5", &output).unwrap() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn fable_cache_read_is_the_documented_exception() {
        let p = Pricing::load(None).unwrap();
        let u = Usage {
            cache_read: 1_000_000,
            ..Default::default()
        };
        assert!((p.usd_claude("claude-fable-5-1", &u).unwrap() - 0.25).abs() < 1e-9);
        assert!((p.usd_claude("claude-opus-5", &u).unwrap() - 0.50).abs() < 1e-9);
    }

    #[test]
    fn fable_5_2_is_priced_with_cheap_cache_read() {
        let p = Pricing::load(None).unwrap();
        assert!(p.rate("claude-fable-5-2").is_some());
        assert_eq!(p.resolve("fable").as_deref(), Some("claude-fable-5-2"));
        let u = Usage {
            cache_read: 1_000_000,
            ..Default::default()
        };
        assert!((p.usd_claude("claude-fable-5-2", &u).unwrap() - 0.20).abs() < 1e-9);
    }

    #[test]
    fn ttl_split_is_used_when_present() {
        let r = Rate {
            input: 10.0,
            cache_write_5m: 12.5,
            cache_write_1h: 20.0,
            cache_read: 0.25,
            output: 50.0,
            long_context: None,
        };
        let split = Usage {
            cache_creation: 1_000_000,
            cache_creation_1h: 1_000_000,
            ..Default::default()
        };
        let unsplit = Usage {
            cache_creation: 1_000_000,
            ..Default::default()
        };
        assert!((usd_for(&r, &split) - 20.0).abs() < 1e-9);
        assert!((usd_for(&r, &unsplit) - 12.5).abs() < 1e-9);
    }

    #[test]
    fn haiku_5_5_resolves_and_tiers_per_request() {
        let p = Pricing::load(None).unwrap();
        for name in ["claude-haiku-5-5", "claude-haiku-5-5-20261001", "haiku"] {
            assert_eq!(
                p.resolve(name).as_deref(),
                Some("claude-haiku-5-5"),
                "{name}"
            );
        }
        assert_eq!(
            p.resolve("claude-haiku-4-5").as_deref(),
            Some("claude-haiku-4-5")
        );
        let m = "claude-haiku-5-5";
        let small = Usage {
            input: 1_000,
            cache_read: 50_000,
            output: 1_000_000,
            ..Default::default()
        };
        let want = (1_000.0 * 0.10 + 50_000.0 * 0.01 + 1_000_000.0 * 0.50) / 1e6;
        assert!((p.usd_claude(m, &small).unwrap() - want).abs() < 1e-9);
        let big = Usage {
            cache_read: 150_000,
            ..Default::default()
        };
        assert!((p.usd_claude(m, &big).unwrap() - 150_000.0 * 0.05 / 1e6).abs() < 1e-12);
        // Exactly 100_000 stays on the base rate; 100_001 tips over.
        let edge = Usage {
            input: 1,
            cache_read: 99_999,
            ..Default::default()
        };
        assert!((p.usd_claude(m, &edge).unwrap() - (0.10 + 99_999.0 * 0.01) / 1e6).abs() < 1e-12);
        let over = Usage {
            input: 1,
            cache_read: 100_000,
            ..Default::default()
        };
        assert!((p.usd_claude(m, &over).unwrap() - (0.50 + 100_000.0 * 0.05) / 1e6).abs() < 1e-12);
        let writes = Usage {
            cache_creation: 100_001,
            cache_creation_1h: 100_001,
            ..Default::default()
        };
        assert!((p.usd_claude(m, &writes).unwrap() - 100_001.0 * 1.00 / 1e6).abs() < 1e-12);
        // Aggregated paths stay on the base tier.
        assert!((p.usd_claude_base(m, &big).unwrap() - 150_000.0 * 0.01 / 1e6).abs() < 1e-12);
        assert!(
            (p.usd_tokens_base(m, 0, 0, 150_000, 0).unwrap() - 150_000.0 * 0.01 / 1e6).abs()
                < 1e-12
        );
    }
}
