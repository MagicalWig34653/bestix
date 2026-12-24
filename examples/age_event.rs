//! Test helper: moves an event of the database named by DATABASE_URL into the past, which the service refuses
//! to do for a published one.

use sqlx::{Connection, MySqlConnection};

#[tokio::main]
async fn main() {
    let name = std::env::args().nth(1).expect("event name");
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let mut c = MySqlConnection::connect(&url)
        .await
        .expect("database server");
    let done = sqlx::query(
        "UPDATE events SET starts_at = '2025-05-09T18:00', ends_at = NULL WHERE name = ?",
    )
    .bind(name)
    .execute(&mut c)
    .await
    .expect("update");
    assert_eq!(done.rows_affected(), 1, "no such event");
}
