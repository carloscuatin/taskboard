use std::thread;

use super::*;
use crate::test_support::run;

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
