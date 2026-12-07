use sqlx::PgPool;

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

    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .expect("count users");
    assert_eq!(users, 0);
}
