use std::cell::RefCell;
use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};

use taskboard_application::{AddUserError, BoxError, PasswordHasher, UserRepository};
use taskboard_domain::{Email, Password, PasswordHash, User};
use tokio::sync::Notify;
use tracing::Level;

/// A store in memory. Its clones share the users, so a test keeps one to look at them.
#[derive(Clone, Default)]
pub struct MemoryStore {
    users: Arc<Mutex<Vec<(Email, PasswordHash)>>>,
    failure: Option<&'static str>,
}

impl MemoryStore {
    pub fn failing_with(message: &'static str) -> Self {
        Self {
            failure: Some(message),
            ..Self::default()
        }
    }

    pub fn users(&self) -> Vec<(Email, PasswordHash)> {
        self.users.lock().expect("the store lock").clone()
    }
}

impl UserRepository for MemoryStore {
    async fn add(&self, email: &Email, password_hash: &PasswordHash) -> Result<(), AddUserError> {
        if let Some(message) = self.failure {
            return Err(AddUserError::Unexpected(message.into()));
        }

        let mut users = self.users.lock().expect("the store lock");
        if users.iter().any(|(stored, _)| stored == email) {
            return Err(AddUserError::EmailTaken);
        }
        users.push((email.clone(), password_hash.clone()));
        Ok(())
    }

    async fn find_by_email(&self, _email: &Email) -> Result<Option<User>, BoxError> {
        unimplemented!("registration does not look users up")
    }
}

/// Its clones share the count of calls.
#[derive(Clone, Default)]
pub struct FakeHasher {
    calls: Arc<AtomicUsize>,
}

impl FakeHasher {
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl PasswordHasher for FakeHasher {
    async fn hash(&self, password: Password) -> Result<PasswordHash, BoxError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(fake_hash(&password))
    }
}

// Reversed, so a test can tell passwords apart without the hash containing one.
fn fake_hash(password: &Password) -> PasswordHash {
    PasswordHash::new(password.expose().chars().rev().collect())
}

/// A hasher that says when it has started and then waits to be released.
#[derive(Clone, Default)]
pub struct GatedHasher {
    pub started: Arc<Notify>,
    pub release: Arc<Notify>,
}

impl PasswordHasher for GatedHasher {
    async fn hash(&self, password: Password) -> Result<PasswordHash, BoxError> {
        self.started.notify_one();
        self.release.notified().await;
        Ok(fake_hash(&password))
    }
}

thread_local! {
    static CAPTURED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// The log lines written on the thread of the test.
///
/// The subscriber is global and writes to a buffer of the current thread. One installed per test
/// is not enough: `tracing` remembers for each call site whether anyone listens, and a test running
/// in parallel without a subscriber can leave it remembered as unheard.
pub struct Logs;

impl Logs {
    pub fn capture() -> Self {
        static SUBSCRIBER: Once = Once::new();

        SUBSCRIBER.call_once(|| {
            tracing_subscriber::fmt()
                .with_max_level(Level::TRACE)
                .with_writer(|| ThreadBuffer)
                .init();
        });
        CAPTURED.with_borrow_mut(Vec::clear);

        Logs
    }

    pub fn text(&self) -> String {
        CAPTURED.with_borrow(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }
}

struct ThreadBuffer;

impl Write for ThreadBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        CAPTURED.with_borrow_mut(|captured| captured.extend_from_slice(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
