# Taskboard — architecture

A multi-user API for projects and tasks. Users register, log in and belong to projects with a role
(`owner`, `editor` or `viewer`); a global `admin` manages users. The project exists to learn Rust
(axum, sqlx) and Vue 3, and to practise authentication and authorization end to end.

## Current status

The four API crates and the Vue app build, and every gate passes. The domain has the value objects
`Email` and `Password`, which can only be obtained by parsing text, an opaque `PasswordHash`, an
opaque `UserId` and the `User` entity that holds an id, an email and a password hash.
`application` has the register user and login use cases with their ports, `UserRepository`
(`add` and `find_by_email`), `PasswordHasher` and `PasswordVerifier`. `adapters` has two adapters:
`Argon2PasswordHasher`, which implements the two password ports with argon2id and computes the decoy
hash of the login, and `PostgresUserRepository`, which implements `UserRepository` on the `users`
table with sqlx. `api` is an HTTP server that opens and migrates the database at startup and serves
`POST /auth/register`. Login has no endpoint and does not issue tokens yet.

## Decisions

### 1. Stack and layers

**Backend.** Rust (edition 2024) with axum on tokio, sqlx on Postgres, argon2 for passwords,
jsonwebtoken for access tokens and utoipa for the OpenAPI contract. **Frontend.** Vue 3 with Vite as
a static SPA, Pinia, Vue Router and TanStack Query, in a separate `web/` directory of the same
repository, so a contract change and its client land in one pull request.

**Layers are crates.** `domain` has no workspace dependencies; `application` (use cases and ports)
depends on `domain`; `adapters` (Postgres, hashing, tokens) depends on `application` and `domain`;
`api` (HTTP and wiring) depends on `domain`, `application` and `adapters`, and parses what it
receives into domain types. The compiler rejects an import against the arrow. `cargo deny` closes the other gap: `sqlx`, `argon2`, `jsonwebtoken`, `axum`,
`utoipa` and `tokio` may be dependencies of the outer crates only. One that no crate uses yet is
banned outright until it is added, and the crates allowed to use `tokio` include the third-party
ones that run on it.

**Ports are traits in `application`** whose methods return a `Send` future
(`-> impl Future<Output = ...> + Send`), because a plain `async fn` in a public trait cannot promise
`Send`. A use case is generic over its ports and is tested with hand-written doubles and a minimal
`block_on` from the standard library, with no runtime, database or third-party crate. An adapter is
tested against the real library it wraps; the hashing tests build a tokio runtime inside the test
and need no database, while the store tests run against Postgres 18, each on a new database with
the migrations applied.

**Migrations are applied when the server starts**, from `adapters`, so an empty database needs no
manual step. `api` never names a type of the database library: it gets a `PostgresDatabase`, which
opens the pool, migrates it and hands out the repositories.

**Stopping has a time limit.** On SIGTERM or Ctrl-C the server takes no new connections and gives
the requests in flight 8 seconds to finish, then closes the database and exits, so that a client
that never finishes its request cannot make Docker kill the process.

**The edge is tested without a socket.** The router is generic over the ports, so its tests build
it with their own doubles and send it requests directly, with no database or hashing.

**Queries are checked at compile time** against the schema. Their metadata is committed in
`api/.sqlx/`, so building and CI compilation need no running database.

**Everything runs in Docker.** Rust, Node and Postgres never run on the host, because build scripts
and procedural macros of third-party crates would otherwise execute on it. Build output and
dependency caches live in named volumes.

Discarded: Actix and Rocket (axum is the tower-based standard and composes with its middleware);
Nuxt (a Node server layer would duplicate what the API does); micro frontends (one developer, one
product); Husky and commitlint on the host (they need Node outside Docker, so commit messages are
validated in CI and the local hook only checks formatting).

### 2. Authentication and authorization

- Passwords are hashed with argon2id and never stored or logged in clear text.
- The cost is the OWASP minimum, 19 MiB of memory, 2 passes and 1 thread, written in the adapter so
  that a new library default cannot change it. Every hash has its own random salt and is kept as a
  PHC string, and verification uses the cost written in that string, so older hashes keep working
  after the cost changes. A hash that cannot be read or checked is a fault, never a wrong password.
- Hashing and verifying run on the blocking thread pool, so they do not stall other requests.
- At most four of them run at once in the process, which bounds their memory to about 76 MiB; the
  rest wait their turn. Every copy of the hasher shares the limit, and a slot is freed when its
  computation ends, even if the request that asked for it is gone.
- A short-lived access token (JWT, 15 minutes) and an opaque refresh token, stored hashed and
  rotated on every use. Reusing a rotated token revokes the whole token family.
- Tokens travel in `httpOnly`, `Secure`, `SameSite=Lax` cookies. Requests that change state also
  need an anti-CSRF header.
- Login and registration are rate limited, and their errors never reveal whether an email exists.
- Registration answers a new and a taken email with the same `202` and no body, and logs nothing
  about the taken one. Until addresses are verified, someone who registers an email and then logs in
  with the same password learns whether it was free.
- Registration is limited per address of the connection, never one taken from a header: 5 requests
  in a burst, then one every 12 minutes, rejected ones included. IPv6 clients are counted by their
  /64. Past the budget the answer is `429 too_many_requests` with `Retry-After`, without reading the
  body. The budgets live in memory, and those that are full again are dropped every minute.
- An unexpected failure answers a generic error and is logged with its chain of causes, never with
  the request body, the email or the password.
- Authorization is decided by the user's role in the project of the resource (`owner`, `editor`,
  `viewer`); the global `admin` role only manages users.
- Input is validated at the edge, and domain errors are translated to HTTP without leaking
  internals.
- An error answer is JSON `{code, message}`: `invalid_body`, `body_too_large` (over 4096 bytes),
  `invalid_email`, `password_too_short`, `password_too_long`, `too_many_requests` and `internal`. No message repeats what
  was received, and a body with a field that is not expected is rejected.
- A password is 15 to 128 characters, counted as Unicode code points. It is kept exactly as typed,
  with no trimming and no composition rules.
- The identity of a user is their email address in its normalized form: trimmed and lowercased as
  ASCII. Internationalized domains are accepted in their `xn--` form only.
- A user id is an opaque 128-bit number that the store assigns, never the domain. It is a random
  (version 4) Postgres `uuid`, so it reveals nothing about how many users exist or when they joined.
- The database keeps the normalized email unique and rejects one that is not normalized. A repeated
  email is detected by the insert itself, with no lookup before it, and leaves no error in the
  database log.
- An error from the store keeps the SQLSTATE code and the constraint name, never the values of the
  row, because errors end up in logs.
- Login answers an unknown email and a wrong password with the same single error. When the email is
  unknown the password is still verified once, against a decoy hash computed with the real hasher,
  and the result is discarded, so the two cases take the same time.

### 3. Rust code layout

- Imports go in three groups separated by a blank line: `std`, external crates, then `crate` and
  `super`. `rustfmt` sorts each group but cannot create the groups on the stable toolchain.
- In a file the main type comes first, then its inherent `impl`, then its trait impls.
- The error of a type lives in an `error.rs` next to it. Private helpers that get their own file sit
  there too, named after what they hold, such as `rules.rs` or `blocking.rs`.
- Migrations live in `api/crates/adapters/migrations/`, one per schema change, and are never edited
  once merged.
- Unit tests live in a `tests.rs` child module (`#[cfg(test)] mod tests;`), so they can reach the
  private fields of their parent.
- A comment says why, never what: it stays only if deleting it leaves something that the code does
  not show.
