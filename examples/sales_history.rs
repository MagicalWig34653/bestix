//! Test helper: gives an event of the database named by DATABASE_URL an invented sales history, which no
//! interface can do. Arguments: event name, days from today until the event (negative once it is over) and the
//! orders as "days-before:tickets,…". Every second order is paid.

use bestix::crypto::DataKey;
use bestix::orders::{self, NewOrder};
use sqlx::MySqlPool;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, offset, history] = args.as_slice() else {
        panic!("usage: sales_history NAME DAYS_UNTIL BEFORE:TICKETS,...");
    };
    let offset: i64 = offset.parse().expect("days until the event");
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let key = DataKey::parse(&std::env::var("BESTIX_DATA_KEY").expect("BESTIX_DATA_KEY"))
        .expect("data key");
    let db = MySqlPool::connect(&url).await.expect("database server");
    let (event, ticket): (u64, u64) = sqlx::query_as(
        "SELECT e.id, t.id FROM events e JOIN ticket_types t ON t.event_id = e.id WHERE e.name = ? LIMIT 1",
    )
    .bind(name)
    .fetch_one(&db)
    .await
    .expect("event");
    let mut placed = Vec::new();
    for (i, entry) in history.split(',').enumerate() {
        let (before, tickets) = entry.split_once(':').expect("BEFORE:TICKETS");
        let before: i64 = before.parse().expect("days before");
        assert!(before >= offset, "an order cannot be in the future");
        let order = orders::place(
            &db,
            &key,
            NewOrder {
                event_id: event,
                name: "Kim Muster".into(),
                company: String::new(),
                email: format!("kim{i}@example.test"),
                street: String::new(),
                postal_code: String::new(),
                city: String::new(),
                buyer_reference: String::new(),
                newsletter: false,
                campaign: String::new(),
                earlier_order: String::new(),
                account: None,
                items: vec![(ticket, tickets.parse().expect("tickets"))],
            },
        )
        .await
        .map_err(|e| e.message().to_string())
        .expect("order");
        placed.push((order.id, before));
    }
    sqlx::query(
        "UPDATE events SET starts_at = TIMESTAMP(DATE(UTC_TIMESTAMP() + INTERVAL 1 HOUR) + INTERVAL ? DAY, '12:00') \
         WHERE id = ?",
    )
    .bind(offset)
    .bind(event)
    .execute(&db)
    .await
    .expect("move event");
    for (i, (order, before)) in placed.into_iter().enumerate() {
        sqlx::query(
            "UPDATE orders o JOIN events e ON e.id = o.event_id SET o.created_at = e.starts_at - INTERVAL ? DAY, \
             o.status = IF(?, 'paid', o.status), o.paid_at = IF(?, e.starts_at - INTERVAL ? DAY, NULL) WHERE o.id = ?",
        )
        .bind(before)
        .bind(i % 2 == 0)
        .bind(i % 2 == 0)
        .bind(before)
        .bind(order)
        .execute(&db)
        .await
        .expect("backdate");
    }
}
