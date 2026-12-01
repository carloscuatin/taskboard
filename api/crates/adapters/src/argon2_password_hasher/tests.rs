use std::thread;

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

#[test]
fn blocking_work_runs_on_another_thread() {
    let caller = thread::current().id();

    let worker = run(run_blocking(|| thread::current().id())).expect("the work finishes");

    assert_ne!(worker, caller);
}

#[test]
fn a_panic_in_blocking_work_is_a_fault_without_its_message() {
    let result = run(run_blocking::<_, ()>(|| panic!("horse-battery-staple")));

    let error = result.expect_err("a panic is a fault");
    assert!(matches!(error, Argon2Error::TaskFailed));
    assert!(!format!("{error:?}").contains("horse-battery-staple"));
    assert!(!format!("{error}").contains("horse-battery-staple"));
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
