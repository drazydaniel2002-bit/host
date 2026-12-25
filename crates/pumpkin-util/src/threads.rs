//! Majestic Host: how many threads the engine may use.
//!
//! The guardian decides it from the PC and the chosen mode, so a server can leave cores free for a game running on the
//! same machine. Without its variables every pool keeps Pumpkin's defaults.
use std::{env, sync::OnceLock, thread};

const MAX: usize = 1024;

fn from_env(name: &str) -> Option<usize> {
    env::var(name)
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|n| (1..=MAX).contains(n))
}

/// Threads for the whole engine: `MAJESTIC_HILOS`, or what the processor has.
#[must_use]
pub fn budget() -> usize {
    static BUDGET: OnceLock<usize> = OnceLock::new();
    *BUDGET.get_or_init(|| {
        from_env("MAJESTIC_HILOS")
            .unwrap_or_else(|| thread::available_parallelism().map_or(1, std::num::NonZero::get))
    })
}

/// Threads that generate terrain in each dimension: `MAJESTIC_HILOS_TERRENO`, or half the budget.
#[must_use]
pub fn terrain() -> usize {
    static TERRAIN: OnceLock<usize> = OnceLock::new();
    *TERRAIN.get_or_init(|| {
        from_env("MAJESTIC_HILOS_TERRENO").unwrap_or_else(|| (budget() / 2).clamp(2, 16))
    })
}
