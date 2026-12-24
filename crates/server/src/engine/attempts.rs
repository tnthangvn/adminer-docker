use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv6Addr},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use tokio::time::Instant;

const FREE_FAILURES: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);
const FORGET_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
const SHARED_FAILURES: u32 = 50;
const SHARED_WINDOW: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Wrong,
    Wait(Duration),
}

#[derive(Default)]
pub struct Attempts(Mutex<Failures>);

#[derive(Default)]
struct Failures {
    by_address: HashMap<IpAddr, Failed>,
    known: HashSet<IpAddr>,
    shared: Option<Window>,
}

struct Failed {
    count: u32,
    last: Instant,
}

struct Window {
    count: u32,
    ends: Instant,
}

impl Attempts {
    pub fn check(&self, address: IpAddr, is_right: impl FnOnce() -> bool) -> Result<(), Refusal> {
        let address = source_of(address);
        let now = Instant::now();
        let mut failures = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        failures.forget_old(now);
        if let Some(wait) = failures.wait(address, now) {
            return Err(Refusal::Wait(wait));
        }
        if is_right() {
            failures.by_address.remove(&address);
            failures.known.insert(address);
            return Ok(());
        }
        failures.record(address, now);
        Err(Refusal::Wrong)
    }
}

impl Failures {
    fn forget_old(&mut self, now: Instant) {
        self.by_address
            .retain(|_, failed| now < failed.last + FORGET_AFTER);
        self.shared.take_if(|window| now >= window.ends);
    }

    fn wait(&self, address: IpAddr, now: Instant) -> Option<Duration> {
        let own = self
            .by_address
            .get(&address)
            .map(|failed| failed.last + wait_after(failed.count));
        let shared = self
            .shared
            .as_ref()
            .filter(|window| window.count >= SHARED_FAILURES && !self.known.contains(&address))
            .map(|window| window.ends);
        own.max(shared)
            .map(|until| until.saturating_duration_since(now))
            .filter(|wait| !wait.is_zero())
    }

    fn record(&mut self, address: IpAddr, now: Instant) {
        let failed = self.by_address.entry(address).or_insert(Failed {
            count: 0,
            last: now,
        });
        failed.count = failed.count.saturating_add(1);
        failed.last = now;
        self.shared
            .get_or_insert(Window {
                count: 0,
                ends: now + SHARED_WINDOW,
            })
            .count += 1;
    }
}

fn wait_after(failures: u32) -> Duration {
    match failures.checked_sub(FREE_FAILURES) {
        None => Duration::ZERO,
        Some(extra) => FIRST_WAIT
            .saturating_mul(2u32.saturating_pow(extra))
            .min(LONGEST_WAIT),
    }
}

fn source_of(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let network = address.to_bits() & (u128::MAX << 64);
            Ipv6Addr::from_bits(network).into()
        }
        address => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn address(last: u8) -> IpAddr {
        [10, 0, 0, last].into()
    }

    fn fail(attempts: &Attempts, address: IpAddr) -> Refusal {
        attempts.check(address, || false).unwrap_err()
    }

    #[tokio::test(start_paused = true)]
    async fn five_failures_lead_to_longer_and_longer_waits() {
        let attempts = Attempts::default();
        for _ in 0..5 {
            assert_eq!(fail(&attempts, address(1)), Refusal::Wrong);
        }

        for seconds in [30, 60, 120, 240, 480, 900, 900] {
            let wait = Duration::from_secs(seconds);
            assert_eq!(
                attempts.check(address(1), || panic!("the password must not be checked")),
                Err(Refusal::Wait(wait))
            );
            tokio::time::advance(wait).await;
            assert_eq!(fail(&attempts, address(1)), Refusal::Wrong);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_right_password_or_a_day_clears_the_failures() {
        let attempts = Attempts::default();
        for _ in 0..4 {
            fail(&attempts, address(1));
        }
        assert_eq!(attempts.check(address(1), || true), Ok(()));
        for _ in 0..5 {
            assert_eq!(fail(&attempts, address(1)), Refusal::Wrong);
        }
        assert_eq!(attempts.check(address(2), || true), Ok(()));

        tokio::time::advance(FORGET_AFTER).await;
        for _ in 0..5 {
            assert_eq!(fail(&attempts, address(1)), Refusal::Wrong);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn all_addresses_share_one_limit() {
        let attempts = Attempts::default();
        for last in 0..50 {
            assert_eq!(fail(&attempts, address(last)), Refusal::Wrong);
        }

        assert_eq!(
            attempts.check(address(200), || true),
            Err(Refusal::Wait(SHARED_WINDOW))
        );
        tokio::time::advance(SHARED_WINDOW).await;
        assert_eq!(attempts.check(address(200), || true), Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn the_shared_limit_spares_an_address_that_logged_in_before() {
        let attempts = Attempts::default();
        assert_eq!(attempts.check(address(200), || true), Ok(()));
        for last in 0..50 {
            assert_eq!(fail(&attempts, address(last)), Refusal::Wrong);
        }

        assert_eq!(
            attempts.check(address(201), || true),
            Err(Refusal::Wait(SHARED_WINDOW))
        );
        assert_eq!(attempts.check(address(200), || true), Ok(()));
        for _ in 0..5 {
            assert_eq!(fail(&attempts, address(200)), Refusal::Wrong);
        }
        assert_eq!(
            attempts.check(address(200), || true),
            Err(Refusal::Wait(FIRST_WAIT))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn one_ipv6_network_counts_as_one_address() {
        let attempts = Attempts::default();
        for last in 1..=5 {
            fail(&attempts, format!("2001:db8::{last}").parse().unwrap());
        }

        let neighbour = "2001:db8::ffff".parse().unwrap();
        assert!(matches!(fail(&attempts, neighbour), Refusal::Wait(_)));
        let other = "2001:db8:0:1::1".parse().unwrap();
        assert_eq!(fail(&attempts, other), Refusal::Wrong);

        for _ in 0..5 {
            fail(&attempts, "::ffff:10.0.0.1".parse().unwrap());
        }
        assert!(matches!(fail(&attempts, address(1)), Refusal::Wait(_)));
        tokio::time::advance(HOUR).await;
        assert_eq!(fail(&attempts, address(1)), Refusal::Wrong);
    }
}
