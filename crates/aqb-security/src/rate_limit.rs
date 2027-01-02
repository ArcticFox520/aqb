//! In-memory per-peer fixed-window rate limiter.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitOutcome {
    Allowed { remaining: u32 },
    Limited { retry_after_seconds: u64 },
}

struct Bucket {
    window_start: Instant,
    count: u32,
}

pub struct RateLimiter {
    limit: u32,
    window: Duration,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn per_minute(limit: u32) -> Self {
        Self::new(limit, Duration::from_secs(60))
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn check(&self, peer: IpAddr) -> RateLimitOutcome {
        if self.limit == 0 {
            return RateLimitOutcome::Allowed {
                remaining: u32::MAX,
            };
        }
        let now = Instant::now();
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if buckets.len() > 1024 {
            let window = self.window;
            buckets.retain(|_, bucket| now.duration_since(bucket.window_start) < window);
        }
        let bucket = buckets.entry(peer).or_insert(Bucket {
            window_start: now,
            count: 0,
        });
        if now.duration_since(bucket.window_start) >= self.window {
            bucket.window_start = now;
            bucket.count = 0;
        }
        if bucket.count >= self.limit {
            let elapsed = now.duration_since(bucket.window_start);
            let remaining = self.window.saturating_sub(elapsed);
            let mut retry_after_seconds = remaining.as_secs();
            if remaining.subsec_nanos() > 0 {
                retry_after_seconds = retry_after_seconds.saturating_add(1);
            }
            return RateLimitOutcome::Limited {
                retry_after_seconds: retry_after_seconds.max(1),
            };
        }
        bucket.count += 1;
        RateLimitOutcome::Allowed {
            remaining: self.limit.saturating_sub(bucket.count),
        }
    }
}
