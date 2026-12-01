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
    let hash = run(cheap_hasher().hash(password("horse-battery-staple"))).expect("hashes");

    assert!(!hash.as_str().contains("horse-battery-staple"));
}

#[test]
fn the_recommended_cost_is_written_in_the_hash() {
    let hash =
        run(Argon2PasswordHasher::new().hash(password("horse-battery-staple"))).expect("hashes");

    let rest = hash
        .as_str()
        .strip_prefix("$argon2id$v=19$m=19456,t=2,p=1$")
        .expect("starts with the algorithm and the recommended cost");
    let (salt, output) = rest.split_once('$').expect("a salt and an output");
    assert!(!salt.is_empty());
    assert!(!output.is_empty());
}
