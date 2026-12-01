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
