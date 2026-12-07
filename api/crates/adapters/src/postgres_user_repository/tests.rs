use sqlx::PgPool;
use sqlx::types::Uuid;
use taskboard_application::UserRepository;
use taskboard_domain::{Email, PasswordHash, User};

use super::*;

fn email(text: &str) -> Email {
    Email::parse(text).expect("valid email")
}

async fn try_add(
    repository: &PostgresUserRepository,
    address: &str,
    hash: &str,
) -> Result<(), AddUserError> {
    repository
        .add(&email(address), &PasswordHash::new(hash.to_string()))
        .await
}

async fn add_user(repository: &PostgresUserRepository, address: &str) {
    try_add(repository, address, "fake-hash-value")
        .await
        .expect("add user");
}

async fn look_up(repository: &PostgresUserRepository, address: &str) -> Option<User> {
    repository
        .find_by_email(&email(address))
        .await
        .expect("look up user")
}

async fn find_user(repository: &PostgresUserRepository, address: &str) -> User {
    look_up(repository, address).await.expect("the user exists")
}

async fn count_users(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await
        .expect("count users")
}

#[sqlx::test]
async fn finds_the_user_it_added(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    add_user(&repository, "user@example.com").await;
    let user = find_user(&repository, "user@example.com").await;

    assert_eq!(user.email().as_str(), "user@example.com");
    assert_eq!(user.password_hash().as_str(), "fake-hash-value");
}

#[sqlx::test]
async fn gives_every_user_its_own_random_id(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    add_user(&repository, "first@example.com").await;
    add_user(&repository, "second@example.com").await;
    let first = find_user(&repository, "first@example.com").await;
    let second = find_user(&repository, "second@example.com").await;

    assert_ne!(first.id(), second.id());
    for user in [first, second] {
        assert_eq!(Uuid::from_u128(user.id().as_u128()).get_version_num(), 4);
    }
}

#[sqlx::test]
async fn reads_the_id_stored_in_the_row(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool.clone());

    add_user(&repository, "user@example.com").await;
    let user = find_user(&repository, "user@example.com").await;
    let stored: String = sqlx::query_scalar("SELECT id::text FROM users WHERE email = $1")
        .bind("user@example.com")
        .fetch_one(&pool)
        .await
        .expect("read the id");

    assert_eq!(Uuid::from_u128(user.id().as_u128()).to_string(), stored);
}

#[sqlx::test]
async fn finds_a_user_by_a_differently_written_email(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    add_user(&repository, "user@example.com").await;
    let user = find_user(&repository, " User@Example.COM ").await;

    assert_eq!(user.email().as_str(), "user@example.com");
}

#[sqlx::test]
async fn finds_nobody_in_an_empty_store(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    assert!(look_up(&repository, "nobody@example.com").await.is_none());
}

#[sqlx::test]
async fn finds_nobody_for_an_email_it_does_not_hold(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    add_user(&repository, "user@example.com").await;

    assert!(look_up(&repository, "nobody@example.com").await.is_none());
}

#[sqlx::test]
async fn rejects_a_repeated_email_and_keeps_the_first_hash(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    try_add(&repository, "user@example.com", "first-hash")
        .await
        .expect("add user");
    let result = try_add(&repository, "user@example.com", "second-hash").await;

    assert!(
        matches!(result, Err(AddUserError::EmailTaken)),
        "{result:?}"
    );
    let user = find_user(&repository, "user@example.com").await;
    assert_eq!(user.password_hash().as_str(), "first-hash");
}

#[sqlx::test]
async fn rejects_a_differently_written_repeated_email(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool);

    add_user(&repository, "user@example.com").await;
    let result = try_add(&repository, " User@Example.COM ", "fake-hash-value").await;

    assert!(
        matches!(result, Err(AddUserError::EmailTaken)),
        "{result:?}"
    );
}

#[sqlx::test]
async fn lets_only_one_of_two_simultaneous_registrations_win(pool: PgPool) {
    let repository = PostgresUserRepository::new(pool.clone());

    let attempts = [repository.clone(), repository].map(|repository| {
        tokio::spawn(
            async move { try_add(&repository, "race@example.com", "fake-hash-value").await },
        )
    });
    let mut results = Vec::new();
    for attempt in attempts {
        results.push(attempt.await.expect("the task finishes"));
    }

    let saved = results.iter().filter(|result| result.is_ok()).count();
    let taken = results
        .iter()
        .filter(|result| matches!(result, Err(AddUserError::EmailTaken)))
        .count();
    assert_eq!((saved, taken), (1, 1), "{results:?}");
    assert_eq!(count_users(&pool).await, 1);
}

#[sqlx::test]
async fn the_schema_rejects_a_non_normalized_email(pool: PgPool) {
    let error = sqlx::query("INSERT INTO users (email, password_hash) VALUES ($1, $2)")
        .bind("User@Example.com")
        .bind("fake-hash-value")
        .execute(&pool)
        .await
        .unwrap_err();

    let database_error = error.as_database_error().expect("a database error");
    assert_eq!(
        database_error.code().as_deref(),
        Some("23514"),
        "{database_error}"
    );
    assert_eq!(database_error.constraint(), Some("users_email_normalized"));

    assert_eq!(count_users(&pool).await, 0);
}
