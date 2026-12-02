//! Bounded retries (ADR-0133): at most [`MAX_ATTEMPTS`] tries, a short growing wait between them.

use std::future::Future;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use futures_util::future::BoxFuture;

use crate::A2aError;

/// Tries per call: the first one and two retries.
pub const MAX_ATTEMPTS: u32 = 3;

/// Waits before the second and the third attempt (before jitter).
const BACKOFF: [Duration; 2] = [Duration::from_millis(500), Duration::from_millis(1500)];

/// All waits of one call together never exceed this; a `Retry-After` that does not fit ends the
/// call.
pub const MAX_TOTAL_WAIT: Duration = Duration::from_secs(5);

/// How the client waits between two attempts; tests replace it so that they do not sleep.
pub trait Pause: Send + Sync {
    /// Completes after `wait`.
    fn pause(&self, wait: Duration) -> BoxFuture<'_, ()>;
}

/// Sleeps for real.
pub(crate) struct Sleep;

impl Pause for Sleep {
    fn pause(&self, wait: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(wait))
    }
}

/// A failed attempt: the error, and whether the request most likely did not run on the server.
pub(crate) struct Failure {
    pub error: A2aError,
    pub retry: Option<Retry>,
}

/// Why and after how long (the server's `Retry-After`, if it sent one) to try again.
pub(crate) struct Retry {
    pub reason: String,
    pub after: Option<Duration>,
}

impl Failure {
    /// Never retried: the request may have run, or the answer is final.
    pub fn fatal(error: A2aError) -> Self {
        Self { error, retry: None }
    }

    /// Retried: the request did not reach the agent's work.
    pub fn transient(error: A2aError, reason: &str, after: Option<Duration>) -> Self {
        Self {
            error,
            retry: Some(Retry {
                reason: reason.to_owned(),
                after,
            }),
        }
    }
}

/// +-20 % of `nominal`.
fn jittered(nominal: Duration) -> Duration {
    let random = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let factor = 0.8 + 0.4 * (random as f64 / u64::MAX as f64);
    nominal.mul_f64(factor)
}

/// Runs `attempt` until it succeeds, fails for good, or the bounds are used up.
pub(crate) async fn run<T, Fut>(
    pause: &dyn Pause,
    url: &str,
    mut attempt: impl FnMut() -> Fut,
) -> Result<T, A2aError>
where
    Fut: Future<Output = Result<T, Failure>>,
{
    let mut waited = Duration::ZERO;
    for number in 1..=MAX_ATTEMPTS {
        let failure = match attempt().await {
            Ok(value) => return Ok(value),
            Err(failure) => failure,
        };
        let Some(retry) = failure.retry else {
            return Err(failure.error);
        };
        if number == MAX_ATTEMPTS {
            return Err(A2aError::Http(format!(
                "{}; gave up after {MAX_ATTEMPTS} attempts",
                failure.error
            )));
        }
        let wait = retry
            .after
            .unwrap_or_else(|| jittered(BACKOFF[number as usize - 1]));
        if waited + wait > MAX_TOTAL_WAIT {
            return Err(A2aError::Http(format!(
                "{}; not retried: waiting {:.1} s would exceed the limit of {} s",
                failure.error,
                wait.as_secs_f32(),
                MAX_TOTAL_WAIT.as_secs()
            )));
        }
        eprintln!(
            "ahornblatt a2a: {url}: attempt {number}/{MAX_ATTEMPTS} failed ({}); retrying in {:.1} s",
            retry.reason,
            wait.as_secs_f32()
        );
        pause.pause(wait).await;
        waited += wait;
    }
    unreachable!("the last attempt returns")
}
