use sqlx::PgPool;

use super::*;

#[sqlx::test(migrations = false)]
async fn migrates_an_empty_database_once(pool: PgPool) {
    let database = PostgresDatabase { pool: pool.clone() };

    database.migrate().await.expect("first run");
    database.migrate().await.expect("second run");

    let users_exists: bool = sqlx::query_scalar("SELECT to_regclass('public.users') IS NOT NULL")
        .fetch_one(&pool)
        .await
        .expect("look for the table");
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .expect("count the applied migrations");
    assert!(users_exists);
    assert_eq!(applied, sqlx::migrate!().iter().count() as i64);
}
