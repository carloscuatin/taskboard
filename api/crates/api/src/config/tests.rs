use super::*;

#[test]
fn fails_without_a_database_url() {
    let Err(error) = Config::from_env(|_| None) else {
        panic!("a configuration without a database was accepted");
    };

    assert!(error.to_string().contains("DATABASE_URL"));
}
