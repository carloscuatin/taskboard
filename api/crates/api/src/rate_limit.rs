use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use governor::clock::{Clock, DefaultClock};
use governor::middleware::NoOpMiddleware;
use governor::state::keyed::HashMapStateStore;
use governor::{Quota, RateLimiter};
use tokio::time::interval;

use crate::error::ApiError;

// Enough to get a registration wrong a few times, and expensive for someone sweeping emails.
const BURST: NonZeroU32 = NonZeroU32::new(5).unwrap();
const ONE_MORE_EVERY: Duration = Duration::from_secs(12 * 60);

const CLEANUP_EVERY: Duration = Duration::from_secs(60);

pub fn registration_quota() -> Quota {
    Quota::with_period(ONE_MORE_EVERY)
        .expect("the period is not zero")
        .allow_burst(BURST)
}

/// A budget of requests per client address. It is generic over the clock so that a test can move
/// the time forward.
pub struct ClientLimiter<C: Clock = DefaultClock> {
    limiter: RateLimiter<IpAddr, HashMapStateStore<IpAddr>, C, NoOpMiddleware<C::Instant>>,
    clock: C,
}

impl<C: Clock + Clone> ClientLimiter<C> {
    pub fn new(quota: Quota, clock: C) -> Self {
        Self {
            limiter: RateLimiter::hashmap_with_clock(quota, clock.clone()),
            clock,
        }
    }

    /// Counts a request, or answers how long the client has to wait.
    pub fn check(&self, address: IpAddr) -> Result<(), Duration> {
        self.limiter
            .check_key(&client_key(address))
            .map_err(|refusal| refusal.wait_time_from(self.clock.now()))
    }

    /// Drops the clients whose budget is full again, so it changes no decision.
    pub fn forget_idle(&self) {
        self.limiter.retain_recent();
        self.limiter.shrink_to_fit();
    }

    #[cfg(test)]
    fn tracked(&self) -> usize {
        self.limiter.len()
    }
}

/// Runs for as long as the server does, so the memory does not grow with every address seen.
pub async fn forget_idle_periodically(limiter: Arc<ClientLimiter>) {
    let mut ticks = interval(CLEANUP_EVERY);

    loop {
        ticks.tick().await;
        limiter.forget_idle();
    }
}

/// Turns a client away before its body is read. The address is the one of the connection: a header
/// such as `X-Forwarded-For` is written by whoever sends the request.
pub async fn limit_by_client(
    State(limiter): State<Arc<ClientLimiter>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    limiter
        .check(peer.ip())
        .map_err(ApiError::TooManyRequests)?;

    Ok(next.run(request).await)
}

/// The address a request counts against. An IPv6 client usually controls a whole /64, so the /64 is
/// what counts. An IPv4 address written as IPv6 is turned back first: cut to its /64, every one of
/// them would share a single budget.
fn client_key(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V4(address) => IpAddr::V4(address),
        IpAddr::V6(address) => {
            let prefix = u128::from(address) & (u128::MAX << 64);
            IpAddr::V6(Ipv6Addr::from(prefix))
        }
    }
}

#[cfg(test)]
mod tests;
