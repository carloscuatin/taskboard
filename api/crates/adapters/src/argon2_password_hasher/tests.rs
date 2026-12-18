use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::*;
use crate::test_support::run;

fn password(text: &str) -> Password {
    Password::parse(text.to_string()).expect("a valid password")
}

/// The lowest cost argon2 accepts: the real one takes too long in a debug build.
fn cheap_hasher() -> Argon2PasswordHasher {
    Argon2PasswordHasher::with_params(Params::new(8, 1, 1, None).expect("a valid cost"))
}

fn hash_with(hasher: &Argon2PasswordHasher, text: &str) -> PasswordHash {
    run(hasher.hash(password(text))).expect("hashes")
}

fn verifies(hasher: &Argon2PasswordHasher, text: &str, hash: &PasswordHash) -> bool {
    run(hasher.verify(password(text), hash)).expect("the hash can be read")
}

fn verification_fault(stored: &str) -> BoxError {
    let hash = PasswordHash::new(stored.to_string());

    run(cheap_hasher().verify(password("horse-battery-staple"), &hash))
        .expect_err("a hash that cannot be used is a fault")
}

fn assert_unreadable(stored: &str) {
    let error = verification_fault(stored);

    assert!(matches!(
        error.downcast_ref::<Argon2Error>(),
        Some(Argon2Error::UnreadableHash(_))
    ));
    assert!(error.source().is_some());
}

/// Compiles only for a value that can move to another thread; there is nothing to run.
fn assert_send<T: Send>(_: &T) {}

fn slots(limit: usize) -> Arc<Semaphore> {
    Arc::new(Semaphore::new(limit))
}

/// How many jobs are running, and the most that ever ran together.
#[derive(Default)]
struct Gauge {
    running: AtomicUsize,
    peak: AtomicUsize,
}

/// A job that reports its `id` once it starts and then holds its thread until the returned
/// sender is used or dropped, so that a failed test does not hang.
fn held_job(
    id: usize,
    gauge: &Arc<Gauge>,
    started: &UnboundedSender<usize>,
) -> (impl FnOnce() + Send + 'static, mpsc::Sender<()>) {
    let (release, released) = mpsc::channel();
    let gauge = Arc::clone(gauge);
    let started = started.clone();

    let job = move || {
        let running = gauge.running.fetch_add(1, Ordering::SeqCst) + 1;
        gauge.peak.fetch_max(running, Ordering::SeqCst);
        let _ = started.send(id);
        let _ = released.recv();
        gauge.running.fetch_sub(1, Ordering::SeqCst);
    };

    (job, release)
}

#[test]
fn runs_at_most_the_limit_of_jobs_at_once() {
    run(async {
        let slots = slots(2);
        let gauge = Arc::new(Gauge::default());
        let (started, mut starts) = unbounded_channel();

        let (jobs, releases): (Vec<_>, Vec<_>) = (0..5)
            .map(|id| {
                let (job, release) = held_job(id, &gauge, &started);
                let slots = Arc::clone(&slots);
                let task = tokio::spawn(async move { run_blocking(&slots, job).await });

                (task, release)
            })
            .unzip();

        let mut running = VecDeque::new();
        for _ in 0..2 {
            running.push_back(starts.recv().await.expect("a job starts"));
        }
        assert_eq!(slots.available_permits(), 0);

        for _ in 2..5 {
            let oldest = running.pop_front().expect("a job is running");
            releases[oldest].send(()).expect("the job is waiting");
            running.push_back(starts.recv().await.expect("the next job starts"));
        }
        for id in running {
            releases[id].send(()).expect("the job is waiting");
        }

        for job in jobs {
            job.await
                .expect("the task ends")
                .expect("the work finishes");
        }
        assert_eq!(gauge.peak.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn keeps_the_slot_of_an_abandoned_job_until_it_ends() {
    run(async {
        let slots = slots(1);
        let gauge = Arc::new(Gauge::default());
        let (started, mut starts) = unbounded_channel();

        let (first, release_first) = held_job(1, &gauge, &started);
        let waiter = tokio::spawn({
            let slots = Arc::clone(&slots);
            async move { run_blocking(&slots, first).await }
        });
        assert_eq!(starts.recv().await, Some(1));

        // Awaiting the aborted task makes sure that its future has been dropped.
        waiter.abort();
        assert!(waiter.await.expect_err("it was aborted").is_cancelled());
        assert_eq!(slots.available_permits(), 0);

        let (second, release_second) = held_job(2, &gauge, &started);
        let waiter = tokio::spawn({
            let slots = Arc::clone(&slots);
            async move { run_blocking(&slots, second).await }
        });

        // Gives the second job the chance to start if it did not need the slot. Nothing reports
        // that a job stays waiting, so only time can show it.
        tokio::task::yield_now().await;
        thread::sleep(Duration::from_millis(100));
        assert!(starts.try_recv().is_err());

        release_first
            .send(())
            .expect("the first job is still running");
        assert_eq!(starts.recv().await, Some(2));
        release_second.send(()).expect("the second job is waiting");

        waiter
            .await
            .expect("the task ends")
            .expect("the work finishes");
        assert_eq!(gauge.peak.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn copies_share_one_limit_of_four() {
    let hasher = Argon2PasswordHasher::new();

    let copy = hasher.clone();

    assert!(Arc::ptr_eq(&hasher.slots, &copy.slots));
    assert_eq!(copy.slots.available_permits(), 4);
}

#[test]
fn blocking_work_runs_on_another_thread() {
    let caller = thread::current().id();

    let worker =
        run(run_blocking(&slots(1), || thread::current().id())).expect("the work finishes");

    assert_ne!(worker, caller);
}

#[test]
fn a_panic_in_blocking_work_is_a_fault_without_its_message() {
    let slots = slots(1);

    let result = run(run_blocking::<_, ()>(&slots, || {
        panic!("horse-battery-staple")
    }));

    let error = result.expect_err("a panic is a fault");
    assert!(matches!(error, Argon2Error::TaskFailed));
    assert!(!format!("{error:?}").contains("horse-battery-staple"));
    assert!(!format!("{error}").contains("horse-battery-staple"));
    assert_eq!(slots.available_permits(), 1);
}

#[test]
fn the_hash_does_not_contain_the_password() {
    let hash = hash_with(&cheap_hasher(), "horse-battery-staple");

    assert!(!hash.as_str().contains("horse-battery-staple"));
}

#[test]
fn the_recommended_cost_is_written_in_the_hash() {
    let hash = hash_with(&Argon2PasswordHasher::new(), "horse-battery-staple");

    let rest = hash
        .as_str()
        .strip_prefix("$argon2id$v=19$m=19456,t=2,p=1$")
        .expect("starts with the algorithm and the recommended cost");
    let (salt, output) = rest.split_once('$').expect("a salt and an output");
    assert!(!salt.is_empty());
    assert!(!output.is_empty());
}

#[test]
fn a_hashed_password_verifies() {
    let hasher = cheap_hasher();
    let hash = hash_with(&hasher, "horse-battery-staple");

    assert!(verifies(&hasher, "horse-battery-staple", &hash));
}

#[test]
fn two_hashes_of_the_same_password_differ() {
    let hasher = cheap_hasher();

    let first = hash_with(&hasher, "horse-battery-staple");
    let second = hash_with(&hasher, "horse-battery-staple");

    assert_ne!(first, second);
    assert!(verifies(&hasher, "horse-battery-staple", &first));
    assert!(verifies(&hasher, "horse-battery-staple", &second));
}

#[test]
fn a_wrong_password_does_not_match() {
    let hasher = cheap_hasher();
    let hash = hash_with(&hasher, "horse-battery-staple");

    assert!(!verifies(&hasher, "correct-horse-battery", &hash));
}

#[test]
fn another_users_password_does_not_match_their_hash() {
    let hasher = cheap_hasher();
    let first = hash_with(&hasher, "first-user-password");
    let second = hash_with(&hasher, "second-user-password");

    assert!(!verifies(&hasher, "first-user-password", &second));
    assert!(!verifies(&hasher, "second-user-password", &first));
}

#[test]
fn a_hash_with_a_lower_cost_still_verifies() {
    let hash = hash_with(&cheap_hasher(), "horse-battery-staple");
    let recommended = Argon2PasswordHasher::new();

    assert!(verifies(&recommended, "horse-battery-staple", &hash));
    assert!(!verifies(&recommended, "correct-horse-battery", &hash));
}

#[test]
fn text_that_is_not_a_hash_is_a_fault() {
    assert_unreadable("not-a-password-hash");
}

#[test]
fn an_empty_hash_is_a_fault() {
    assert_unreadable("");
}

#[test]
fn a_bcrypt_hash_is_a_fault() {
    // The shape of a bcrypt hash with made-up content.
    let stored = format!("$2b$12${}", "a".repeat(53));

    verification_fault(&stored);
}

#[test]
fn a_verification_fault_does_not_carry_the_password() {
    let error = verification_fault("not-a-password-hash");

    assert!(!format!("{error:?}").contains("horse-battery-staple"));
    assert!(!format!("{error}").contains("horse-battery-staple"));
    assert!(!error.to_string().is_empty());
}

#[test]
fn a_readable_hash_that_cannot_be_checked_is_a_fault() {
    // Valid PHC text with made-up content, so it gets past parsing and fails afterwards.
    let error = verification_fault("$not-argon2$c2FsdHNhbHQ$aGFzaGhhc2hoYXNoaGFzaA");

    assert!(matches!(
        error.downcast_ref::<Argon2Error>(),
        Some(Argon2Error::Hashing(_))
    ));
}

#[test]
fn the_decoy_carries_the_hasher_cost() {
    let decoy = run(cheap_hasher().decoy_hash()).expect("computes the decoy");

    assert!(decoy.as_str().starts_with("$argon2id$v=19$m=8,t=1,p=1$"));
}

#[test]
fn verifying_against_the_decoy_is_an_answer() {
    let hasher = cheap_hasher();
    let decoy = run(hasher.decoy_hash()).expect("computes the decoy");

    assert!(!verifies(&hasher, "horse-battery-staple", &decoy));
}

#[test]
fn the_hashing_futures_are_send() {
    let hasher = cheap_hasher();
    let stored = PasswordHash::new("fake-hash-value".to_string());

    assert_send(&hasher.hash(password("horse-battery-staple")));
    assert_send(&hasher.verify(password("horse-battery-staple"), &stored));
    assert_send(&hasher.decoy_hash());
}

#[test]
fn a_hash_without_a_salt_or_an_output_is_a_fault() {
    assert_unreadable("$argon2id$v=19$m=8,t=1,p=1");
}

#[test]
fn a_hash_without_an_output_is_a_fault() {
    assert_unreadable("$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ");
}
