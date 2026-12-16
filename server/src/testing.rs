//! What the database tests share. They need a Postgres to write to: set
//! TEST_DATABASE_URL to one (each test makes its own users, so they don't get in
//! each other's way), or they're skipped. See the README's "Team server" section.

use sqlx::PgPool;
use toolkit_sync::api::UserInfo;
use uuid::Uuid;

use crate::accounts::create_user;

pub async fn database() -> Option<PgPool> {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL isn't set, so this database test is skipped.");
        return None;
    };
    let db = PgPool::connect(&url).await.expect("connecting to TEST_DATABASE_URL");
    sqlx::migrate!("./migrations").run(&db).await.expect("migrating the test database");
    Some(db)
}

/// A new account with a made-up username.
pub async fn new_user(db: &PgPool) -> UserInfo {
    let name = format!("t{}", &Uuid::new_v4().simple().to_string()[..16]);
    let mut tx = db.begin().await.unwrap();
    let user = create_user(&mut tx, &name, "not a real hash", false).await.unwrap();
    tx.commit().await.unwrap();
    user
}
