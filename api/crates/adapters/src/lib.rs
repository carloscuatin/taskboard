#[allow(dead_code)]
mod argon2_password_hasher;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_builds() {
        assert_eq!(env!("CARGO_PKG_NAME"), "taskboard-adapters");
    }
}
