//! Passwords, sign-in tokens and the sign-in rate limit.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

/// A session ends after this long without being used.
pub const SESSION_IDLE_DAYS: i64 = 90;

// ---------- Usernames and passwords ----------

/// Checks a username and returns it in lowercase, which is how it's stored.
pub fn normalize_username(raw: &str) -> Result<String, AppError> {
    let name = raw.trim().to_lowercase();
    let len = name.chars().count();
    if !(3..=32).contains(&len) {
        return Err(AppError::bad_request("A username needs 3 to 32 characters."));
    }
    if !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')) {
        return Err(AppError::bad_request("A username can only use letters, numbers, dots, dashes and underscores."));
    }
    if !name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::bad_request("A username has to start with a letter or a number."));
    }
    Ok(name)
}

pub fn check_new_password(password: &str) -> Result<(), AppError> {
    let len = password.chars().count();
    if len < 8 {
        return Err(AppError::bad_request("A password needs at least 8 characters."));
    }
    if len > 256 {
        return Err(AppError::bad_request("A password can have at most 256 characters."));
    }
    Ok(())
}

/// How long a sign-in waits for a free hashing slot before the server says it's busy.
const HASHING_QUEUE_WAIT: Duration = Duration::from_secs(10);

/// Runs Argon2 work off the async threads, a few at a time.
///
/// Each hash takes about 19 MiB of memory and tens of milliseconds of a CPU
/// core. On an async worker thread it would stall every other request that
/// thread serves, so it goes to Tokio's blocking pool. That pool allows up to
/// 512 threads, though, and a burst of sign-ins (with many usernames, which the
/// per-username limit doesn't slow) could then use around 10 GB. So at most one
/// hash per CPU core runs at once; the rest wait their turn, which costs almost
/// nothing, and give up with "busy" after [`HASHING_QUEUE_WAIT`].
async fn run_hashing<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, AppError> {
    static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let slots = SLOTS.get_or_init(|| {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        tokio::sync::Semaphore::new(cores)
    });
    let _slot = tokio::time::timeout(HASHING_QUEUE_WAIT, slots.acquire())
        .await
        .map_err(|_| AppError::TooManyRequests("The server is busy. Try again in a moment.".into()))?
        .map_err(|e| AppError::Internal(format!("hashing slots closed: {e}")))?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| AppError::Internal(format!("password task: {e}")))
}

/// Argon2id with a new random salt.
pub async fn hash_password(password: String) -> Result<String, AppError> {
    run_hashing(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| AppError::Internal(format!("hashing a password: {e}")))
    })
    .await?
}

/// Checks a password against a stored hash. With no stored hash (no such user)
/// it checks against a made-up one, so an unknown username takes as long to
/// answer as a known one and the timing doesn't give away who has an account.
/// An error means the check couldn't run (the server is busy), not a wrong password.
pub async fn verify_password(password: String, stored: Option<String>) -> Result<bool, AppError> {
    run_hashing(move || {
        let stored = stored.unwrap_or_else(|| dummy_hash().to_string());
        let Ok(parsed) = PasswordHash::new(&stored) else { return false };
        Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
    })
    .await
}

fn dummy_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(b"no account has this password", &salt)
            .expect("hashing a fixed password")
            .to_string()
    })
}

// ---------- Tokens and codes ----------

/// A new sign-in token, and the hash of it that the database keeps.
pub fn new_token() -> (String, Vec<u8>) {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let hash = hash_token(&token);
    (token, hash)
}

pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// A code that's easy to read out and type, such as `K7QF-M2XP-9RTD`: 12
/// characters from an alphabet without look-alikes (no 0/O, 1/I), about 60 bits.
pub fn new_readable_code() -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 12];
    OsRng.fill_bytes(&mut bytes);
    let chars: Vec<char> = bytes.iter().map(|b| ALPHABET[(*b % 32) as usize] as char).collect();
    chars.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// A code the way it's stored and compared: in capitals, without the dashes
/// and spaces people type or leave out.
pub fn normalize_code(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

/// Compares codes the way people type them: any case, with or without dashes and spaces.
pub fn same_code(a: &str, b: &str) -> bool {
    normalize_code(a) == normalize_code(b)
}

/// Starts a session for a user and returns its token and when it ends.
pub async fn create_session(
    db: impl sqlx::PgExecutor<'_>,
    user_id: Uuid,
    device_name: Option<String>,
) -> Result<(String, DateTime<Utc>), AppError> {
    let (token, hash) = new_token();
    let device_name = device_name.map(|d| d.trim().chars().take(100).collect::<String>()).filter(|d| !d.is_empty());
    let expires_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO sessions (id, user_id, token_hash, device_name, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(days => $5))
         RETURNING expires_at",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(hash)
    .bind(device_name)
    .bind(SESSION_IDLE_DAYS as i32)
    .fetch_one(db)
    .await?;
    Ok((token, expires_at))
}

// ---------- Signed-in requests ----------

/// The person behind a request, from its `Authorization: Bearer <token>` header.
/// Add it as a handler argument to make a route need signing in.
pub struct AuthUser {
    pub user_id: Uuid,
    pub session_id: Uuid,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::Unauthorized("Sign in first.".into()))?;

        // Using a session pushes its end back, so a device in use stays signed in.
        let row: Option<(Uuid, Uuid)> = sqlx::query_as(
            "UPDATE sessions s
                SET last_used_at = now(), expires_at = now() + make_interval(days => $2)
               FROM users u
              WHERE s.token_hash = $1
                AND s.expires_at > now()
                AND u.id = s.user_id
                AND u.disabled_at IS NULL
          RETURNING s.id, s.user_id",
        )
        .bind(hash_token(token))
        .bind(SESSION_IDLE_DAYS as i32)
        .fetch_optional(&state.db)
        .await?;

        let (session_id, user_id) = row.ok_or_else(|| AppError::Unauthorized("Your sign-in has ended. Sign in again.".into()))?;
        Ok(AuthUser { user_id, session_id })
    }
}

// ---------- Rate limit ----------

/// Stops password guessing: after too many wrong passwords for one username,
/// that username can't sign in for a while. Kept in memory, so a restart clears it.
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, (u32, Instant)>>,
    max_failures: u32,
    window: Duration,
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self::with_limits(10, Duration::from_secs(15 * 60))
    }

    pub fn with_limits(max_failures: u32, window: Duration) -> Self {
        Self { failures: Mutex::new(HashMap::new()), max_failures, window }
    }

    pub fn is_blocked(&self, username: &str) -> bool {
        let failures = self.failures.lock().unwrap();
        failures
            .get(username)
            .is_some_and(|(count, since)| *count >= self.max_failures && since.elapsed() < self.window)
    }

    pub fn record_failure(&self, username: &str) {
        let mut failures = self.failures.lock().unwrap();
        if failures.len() > 10_000 {
            let window = self.window;
            failures.retain(|_, (_, since)| since.elapsed() < window);
        }
        let entry = failures.entry(username.to_string()).or_insert((0, Instant::now()));
        if entry.1.elapsed() >= self.window {
            *entry = (0, Instant::now());
        }
        entry.0 += 1;
    }

    pub fn record_success(&self, username: &str) {
        self.failures.lock().unwrap().remove(username);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert_eq!(normalize_username("  Sam_01 ").unwrap(), "sam_01");
        assert_eq!(normalize_username("d.carl-2").unwrap(), "d.carl-2");
        assert!(normalize_username("ab").is_err());
        assert!(normalize_username(&"a".repeat(33)).is_err());
        assert!(normalize_username("sam smith").is_err());
        assert!(normalize_username("-sam").is_err());
        assert!(normalize_username("sám").is_err());
    }

    #[test]
    fn passwords() {
        assert!(check_new_password("short").is_err());
        assert!(check_new_password("long enough").is_ok());
        assert!(check_new_password(&"x".repeat(257)).is_err());
    }

    #[tokio::test]
    async fn hashes_verify_only_the_right_password() {
        let hash = hash_password("correct horse".into()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct horse".into(), Some(hash.clone())).await.unwrap());
        assert!(!verify_password("wrong horse".into(), Some(hash)).await.unwrap());
        assert!(!verify_password("anything".into(), None).await.unwrap());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn many_hashes_at_once_all_finish() {
        let tasks: Vec<_> = (0..20).map(|i| tokio::spawn(hash_password(format!("password {i}")))).collect();
        for task in tasks {
            assert!(task.await.unwrap().unwrap().starts_with("$argon2id$"));
        }
    }

    #[test]
    fn tokens_are_unique_and_hashed() {
        let (a, hash_a) = new_token();
        let (b, _) = new_token();
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert_eq!(hash_token(&a), hash_a);
        assert_eq!(hash_a.len(), 32);
    }

    #[test]
    fn readable_codes() {
        let code = new_readable_code();
        assert_eq!(code.len(), 14);
        assert_eq!(code.matches('-').count(), 2);
        assert!(same_code(&code, &code.to_lowercase().replace('-', " ")));
        assert!(!same_code("ABCD-EFGH-JKLM", "ABCD-EFGH-JKLN"));
    }

    #[test]
    fn limiter_blocks_after_too_many_failures() {
        let limiter = LoginLimiter::with_limits(3, Duration::from_secs(60));
        for _ in 0..2 {
            limiter.record_failure("sam");
        }
        assert!(!limiter.is_blocked("sam"));
        limiter.record_failure("sam");
        assert!(limiter.is_blocked("sam"));
        assert!(!limiter.is_blocked("alex"));
        limiter.record_success("sam");
        assert!(!limiter.is_blocked("sam"));
    }

    #[test]
    fn limiter_forgets_after_the_window() {
        let limiter = LoginLimiter::with_limits(1, Duration::from_millis(20));
        limiter.record_failure("sam");
        assert!(limiter.is_blocked("sam"));
        std::thread::sleep(Duration::from_millis(30));
        assert!(!limiter.is_blocked("sam"));
    }
}
