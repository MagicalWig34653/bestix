//! Test helper: creates an empty database on the server named by TEST_DATABASE_URL.

use sqlx::{AssertSqlSafe, Connection, MySqlConnection};

#[tokio::main]
async fn main() {
    let name = std::env::args().nth(1).expect("database name");
    assert!(
        name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "invalid name"
    );
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let mut c = MySqlConnection::connect(&url)
        .await
        .expect("database server");
    sqlx::raw_sql(AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&mut c)
        .await
        .expect("create");
}
