//! Orders, quota, invoices and payments against a real MariaDB. Several connection pools stand for several
//! replicas: the database is the only thing they share.
#![cfg(feature = "e2e")]

use bestix::accounts::{self, Actor};
use bestix::crypto::DataKey;
use bestix::documents::Design;
use bestix::einvoice::{self, Profile};
use bestix::events::{self, EventInput, TicketTypeInput};
use bestix::orders::{self, NewOrder};
use bestix::{invoices, mails, organizers, payments};
use sqlx::mysql::{MySqlPool, MySqlPoolOptions};
use sqlx::{AssertSqlSafe, Connection, MySqlConnection};
use std::sync::atomic::{AtomicU32, Ordering};

fn key() -> DataKey {
    DataKey::parse(&"11".repeat(32)).unwrap()
}

struct Shop {
    url: String,
    db: MySqlPool,
    owner: Actor,
    event: u64,
    ticket: u64,
}

async fn pool(url: &str) -> MySqlPool {
    MySqlPoolOptions::new()
        .max_connections(8)
        .connect(url)
        .await
        .unwrap()
}

/// A fresh database with one published event: one ticket type at 129 € with `capacity` places.
async fn shop(capacity: Option<u32>) -> Shop {
    static N: AtomicU32 = AtomicU32::new(0);
    let server = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let name = format!(
        "store_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    );
    let mut c = MySqlConnection::connect(&server).await.unwrap();
    for sql in [
        format!("DROP DATABASE IF EXISTS {name}"),
        format!("CREATE DATABASE {name}"),
    ] {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut c)
            .await
            .unwrap();
    }
    let url = format!("{server}/{name}");
    let db = pool(&url).await;
    bestix::migrate(&db).await.unwrap();
    accounts::cli_create_user(&db, "owner@example.test", "Alex", true, "http://x")
        .await
        .unwrap();
    let id: u64 = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    let owner = accounts::actor(&db, id).await.unwrap();
    seller_data(&db).await;
    let (event, ticket) = published_event(&db, &owner, 1, capacity).await;
    Shop {
        url,
        db,
        owner,
        event,
        ticket,
    }
}

/// What an organizer has to state on an invoice.
async fn seller_data(db: &MySqlPool) {
    sqlx::query(
        "UPDATE organizers SET address = 'Beispielweg 1', postal_code = '54321', city = 'Musterdorf', \
         tax_number = 'DE123456789', iban = 'DE02120300000000202051', bic = 'BYLADEM1001', \
         contact_name = 'Kim Beispiel', contact_phone = '+49 30 1234567', contact_email = 'billing@example.test'",
    )
    .execute(db)
    .await
    .unwrap();
}

async fn published_event(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    capacity: Option<u32>,
) -> (u64, u64) {
    let input = EventInput {
        name: "Fachtag".into(),
        starts_at: "2099-03-13T09:00".into(),
        location: "Stadthalle".into(),
        max_per_order: None,
        summary: String::new(),
        description: String::new(),
        ends_at: String::new(),
        address: String::new(),
        paper: String::new(),
        punch: String::new(),
        secret: None,
        ticket_types: vec![TicketTypeInput {
            name: "Teilnahmekarte".into(),
            price_cents: 12900,
            capacity,
            description: String::new(),
            early_price_cents: None,
            early_until: String::new(),
            add_on: false,
        }],
    };
    let id = events::save(db, actor, organizer, None, &input)
        .await
        .unwrap();
    events::publish(db, actor, id).await.unwrap();
    let event = events::get(db, actor, id).await.unwrap();
    (id, event.ticket_types[0].id)
}

fn order(shop: &Shop, quantity: u32, email: &str) -> NewOrder {
    NewOrder {
        event_id: shop.event,
        name: "Robin Beispiel".into(),
        email: email.into(),
        street: "Musterstraße 4".into(),
        postal_code: "12345".into(),
        city: "Beispielstadt".into(),
        buyer_reference: String::new(),
        company: String::new(),
        newsletter: false,
        account: None,
        campaign: String::new(),
        earlier_order: String::new(),
        items: vec![(shop.ticket, quantity)],
    }
}

async fn used(db: &MySqlPool) -> u32 {
    sqlx::query_scalar("SELECT used FROM quotas ORDER BY id LIMIT 1")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn numbers(db: &MySqlPool) -> Vec<String> {
    sqlx::query_scalar("SELECT number FROM invoices ORDER BY id")
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn three_replicas_never_sell_more_than_the_quota_and_numbers_stay_gapless() {
    let s = shop(Some(10)).await;
    let replicas = [pool(&s.url).await, pool(&s.url).await, pool(&s.url).await];
    let mut tasks = tokio::task::JoinSet::new();
    for n in 0..30 {
        let db = replicas[n % 3].clone();
        let new = order(&s, 1, &format!("buyer{n}@example.test"));
        tasks.spawn(async move { orders::place(&db, &key(), new).await });
    }
    let results = tasks.join_all().await;
    let sold = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(sold, 10);
    for failed in results.into_iter().filter_map(|r| r.err()) {
        assert_eq!(failed.status(), 400, "{}", failed.message());
        assert!(failed.message().contains("ausverkauft") || failed.message().contains("Plätze"));
    }
    assert_eq!(used(&s.db).await, 10);
    // Refused orders left neither an order nor a hole in the invoice numbers.
    let year: i32 = sqlx::query_scalar("SELECT YEAR(UTC_TIMESTAMP() + INTERVAL 1 HOUR)")
        .fetch_one(&s.db)
        .await
        .unwrap();
    let mut got = numbers(&s.db).await;
    got.sort();
    let want: Vec<String> = (1..=10).map(|n| format!("RE-{year}-{n:04}")).collect();
    assert_eq!(got, want);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_reservation_is_released_exactly_once_and_its_invoice_cancelled() {
    let s = shop(Some(5)).await;
    let placed = orders::place(&s.db, &key(), order(&s, 2, "a@example.test"))
        .await
        .unwrap();
    assert_eq!(placed.total_cents, 25800);
    assert_eq!(orders::expire_due(&s.db).await.unwrap(), 0, "not due yet");
    sqlx::query("UPDATE orders SET reserved_until = UTC_TIMESTAMP() - INTERVAL 1 MINUTE")
        .execute(&s.db)
        .await
        .unwrap();
    let replicas = [pool(&s.url).await, pool(&s.url).await, pool(&s.url).await];
    let (a, b, c) = tokio::join!(
        orders::expire_due(&replicas[0]),
        orders::expire_due(&replicas[1]),
        orders::expire_due(&replicas[2]),
    );
    assert_eq!(a.unwrap() + b.unwrap() + c.unwrap(), 1);
    assert_eq!(used(&s.db).await, 0);
    let order = orders::get(&s.db, &key(), &s.owner, placed.id)
        .await
        .unwrap();
    assert_eq!(order.status, "expired");
    let invoices = bestix::invoices::of_order(&s.db, &key(), &s.owner, placed.id)
        .await
        .unwrap();
    assert_eq!(invoices.len(), 2);
    assert_eq!(invoices[0].total_cents, 25800);
    assert_eq!(invoices[1].kind, "cancellation");
    assert_eq!(invoices[1].total_cents, -25800);
    assert_eq!(invoices[1].cancels, Some(invoices[0].number.clone()));
    assert_eq!(invoices[0].details.buyer_name, "Robin Beispiel");
    // A reservation that expired cannot be paid any more.
    assert!(orders::mark_paid(&s.db, &s.owner, placed.id).await.is_err());
}

#[tokio::test]
async fn paying_and_cancelling_move_an_order_once() {
    let s = shop(Some(5)).await;
    let placed = orders::place(&s.db, &key(), order(&s, 1, "a@example.test"))
        .await
        .unwrap();
    orders::mark_paid(&s.db, &s.owner, placed.id).await.unwrap();
    assert!(orders::mark_paid(&s.db, &s.owner, placed.id).await.is_err());
    let paid: i64 = sqlx::query_scalar("SELECT CAST(SUM(amount_cents) AS SIGNED) FROM payments")
        .fetch_one(&s.db)
        .await
        .unwrap();
    assert_eq!(paid, 12900);
    assert_eq!(used(&s.db).await, 1);
    orders::cancel(&s.db, &s.owner, placed.id).await.unwrap();
    assert!(orders::cancel(&s.db, &s.owner, placed.id).await.is_err());
    assert_eq!(used(&s.db).await, 0);
    assert_eq!(numbers(&s.db).await.len(), 2);
}

#[tokio::test]
async fn orders_follow_the_rules_of_the_event() {
    let past = shop(None).await;
    // Half an hour ahead in UTC is already over on the clocks at the venue.
    sqlx::query("UPDATE events SET starts_at = UTC_TIMESTAMP() + INTERVAL 30 MINUTE")
        .execute(&past.db)
        .await
        .unwrap();
    let e = orders::place(&past.db, &key(), order(&past, 1, "a@example.test"))
        .await
        .err()
        .unwrap();
    assert_eq!(e.status(), 400, "{}", e.message());

    let s = shop(None).await;
    let k = key();
    for bad in [
        order(&s, 0, "a@example.test"),
        order(&s, 11, "a@example.test"),
        order(&s, 1, "not-an-address"),
        NewOrder {
            items: vec![],
            ..order(&s, 1, "a@example.test")
        },
        NewOrder {
            items: vec![(s.ticket, 6), (s.ticket, 6)],
            ..order(&s, 1, "a@example.test")
        },
        NewOrder {
            items: vec![(999_999, 1)],
            ..order(&s, 1, "a@example.test")
        },
    ] {
        let e = orders::place(&s.db, &k, bad).await.err().unwrap();
        assert_eq!(e.status(), 400, "{}", e.message());
    }
    // A draft cannot be bought from.
    sqlx::query("UPDATE events SET status = 'draft'")
        .execute(&s.db)
        .await
        .unwrap();
    assert!(
        orders::place(&s.db, &k, order(&s, 1, "a@example.test"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn buyer_data_is_encrypted_and_found_only_by_the_exact_address() {
    let s = shop(None).await;
    let k = key();
    orders::place(&s.db, &k, order(&s, 1, "Robin@example.test"))
        .await
        .unwrap();
    // Nothing readable in the database, not even inside the invoice.
    for column in [
        "SELECT buyer_name FROM orders",
        "SELECT buyer_email FROM orders",
        "SELECT buyer_address FROM orders",
        "SELECT email_lookup FROM orders",
        "SELECT data FROM invoices",
    ] {
        let raw: Vec<u8> = sqlx::query_scalar(column).fetch_one(&s.db).await.unwrap();
        let text = String::from_utf8_lossy(&raw).to_lowercase();
        for plain in ["robin", "example", "muster"] {
            assert!(!text.contains(plain), "{column}: {plain}");
        }
    }
    let found = orders::by_email(&s.db, &k, &s.owner, 1, " robin@EXAMPLE.test ")
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].buyer_email, "Robin@example.test");
    assert!(
        orders::by_email(&s.db, &k, &s.owner, 1, "robin@example.tes")
            .await
            .unwrap()
            .is_empty()
    );
    let logged: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM data_access_log")
        .fetch_one(&s.db)
        .await
        .unwrap();
    assert_eq!(logged, 2);
    // Another key reads nothing.
    let other = DataKey::parse(&"22".repeat(32)).unwrap();
    assert!(
        orders::get(&s.db, &other, &s.owner, found[0].id)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn orders_of_one_organizer_stay_hidden_from_another() {
    let s = shop(None).await;
    let k = key();
    let placed = orders::place(&s.db, &k, order(&s, 1, "a@example.test"))
        .await
        .unwrap();
    let other = organizers::create(&s.db, "Zweiter Veranstalter")
        .await
        .unwrap();
    accounts::cli_create_user(&s.db, "other@example.test", "Kim", false, "http://x")
        .await
        .unwrap();
    let id: u64 = sqlx::query_scalar("SELECT id FROM users WHERE email = 'other@example.test'")
        .fetch_one(&s.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_group_members (user_id, group_id) SELECT ?, id FROM user_groups WHERE organizer_id = ? AND name = 'Inhaber'")
        .bind(id)
        .bind(other)
        .execute(&s.db)
        .await
        .unwrap();
    let stranger = accounts::actor(&s.db, id).await.unwrap();
    for status in [
        orders::get(&s.db, &k, &stranger, placed.id)
            .await
            .err()
            .map(|e| e.status()),
        orders::mark_paid(&s.db, &stranger, placed.id)
            .await
            .err()
            .map(|e| e.status()),
        orders::cancel(&s.db, &stranger, placed.id)
            .await
            .err()
            .map(|e| e.status()),
        events::get(&s.db, &stranger, s.event)
            .await
            .err()
            .map(|e| e.status()),
    ] {
        assert_eq!(status, Some(404));
    }
    assert!(
        orders::by_email(&s.db, &k, &stranger, 1, "a@example.test")
            .await
            .is_err()
    );
    // Numbers count per organizer.
    seller_data(&s.db).await;
    let (event, ticket) = published_event(&s.db, &stranger, other, None).await;
    let new = NewOrder {
        event_id: event,
        items: vec![(ticket, 1)],
        ..order(&s, 1, "a@example.test")
    };
    orders::place(&s.db, &k, new).await.unwrap();
    let all = numbers(&s.db).await;
    assert_eq!(all[0], all[1]);
}

#[test]
fn giro_code_follows_the_epc_layout() {
    let code = payments::giro_code(
        "Akademie Beispielstadt",
        "DE02 1203 0000 0000 2020 51",
        "BYLADEM1001",
        25800,
        "RE-2027-0001",
    )
    .unwrap();
    assert_eq!(
        code,
        "BCD\n002\n1\nSCT\nBYLADEM1001\nAkademie Beispielstadt\nDE02120300000000202051\nEUR258.00\n\n\nRE-2027-0001"
    );
    assert!(payments::giro_code("A", "", "", 100, "x").is_err());
    assert!(payments::giro_code("A", "DE02120300000000202051", "", 0, "x").is_err());
}

/// Kept for `scripts/einvoice-check.sh`, which validates the files against the official rules.
fn keep(name: &str, bytes: &[u8]) {
    if let Ok(folder) = std::env::var("EINVOICE_OUT") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(format!("{folder}/{name}"), bytes).unwrap();
    }
}

#[tokio::test]
async fn invoices_are_written_as_zugferd_and_xrechnung() {
    let s = shop(None).await;
    let k = key();
    let mut new = order(&s, 3, "a@example.test");
    new.buyer_reference = "04011000-12345-34".into();
    let placed = orders::place(&s.db, &k, new).await.unwrap();
    orders::cancel(&s.db, &s.owner, placed.id).await.unwrap();
    let invoices = invoices::of_order(&s.db, &k, &s.owner, placed.id)
        .await
        .unwrap();
    assert_eq!(invoices.len(), 2);
    for (invoice, name) in invoices.iter().zip(["invoice", "cancellation"]) {
        let xml = einvoice::xml(invoice, Profile::XRechnung).unwrap();
        assert!(xml.contains("urn:xeinkauf.de:kosit:xrechnung_3.0"), "{xml}");
        assert!(xml.contains("04011000-12345-34"));
        assert!(xml.contains(&invoice.number));
        let pdf = einvoice::pdf(invoice).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        keep(&format!("xrechnung-{name}.xml"), xml.as_bytes());
        keep(&format!("zugferd-{name}.pdf"), &pdf);
        // The same invoice in a design with an own font and the payment code: still a valid archive PDF.
        let designed = einvoice::pdf_in(
            invoice,
            &Design::standard("invoice"),
            Some(include_bytes!("../src/fonts/LiberationSans-Bold.ttf")),
        )
        .unwrap();
        keep(&format!("zugferd-designed-{name}.pdf"), &designed);
    }
    let total = einvoice::xml(&invoices[0], Profile::XRechnung).unwrap();
    assert!(
        total.contains("<ram:DuePayableAmount>387.00</ram:DuePayableAmount>"),
        "{total}"
    );
    let back = einvoice::xml(&invoices[1], Profile::XRechnung).unwrap();
    assert!(
        back.contains("<ram:DuePayableAmount>-387.00</ram:DuePayableAmount>"),
        "{back}"
    );
    assert!(
        back.contains(&invoices[0].number),
        "names the invoice it takes back"
    );

    // A private buyer without reference and address: ZUGFeRD works, XRechnung says what is missing.
    let mut new = order(&s, 1, "b@example.test");
    new.street = String::new();
    new.postal_code = String::new();
    new.city = String::new();
    let placed = orders::place(&s.db, &k, new).await.unwrap();
    let invoice = invoices::of_order(&s.db, &k, &s.owner, placed.id)
        .await
        .unwrap()
        .remove(0);
    assert!(einvoice::xml(&invoice, Profile::XRechnung).is_err());
    keep("zugferd-private.pdf", &einvoice::pdf(&invoice).unwrap());
}

#[tokio::test]
async fn an_invoice_with_characters_outside_the_font_stays_valid_and_its_xml_keeps_them() {
    let s = shop(None).await;
    for sql in [
        "UPDATE events SET name = 'Sommerfest 🎉'",
        "UPDATE ticket_types SET name = 'Karte ❤️'",
        "UPDATE organizers SET name = 'Verein ☀️ 中文'",
    ] {
        sqlx::query(sql).execute(&s.db).await.unwrap();
    }
    let mut new = order(&s, 1, "a@example.test");
    new.name = "王小明".into();
    let placed = orders::place(&s.db, &key(), new).await.unwrap();
    let invoice = invoices::of_order(&s.db, &key(), &s.owner, placed.id)
        .await
        .unwrap()
        .remove(0);
    let xml = einvoice::xml(&invoice, Profile::Zugferd).unwrap();
    for kept in ["王小明", "Karte ❤️", "Verein ☀️ 中文"] {
        assert!(xml.contains(kept), "{kept} missing in {xml}");
    }
    keep("zugferd-symbols.pdf", &einvoice::pdf(&invoice).unwrap());
}

#[tokio::test]
async fn no_invoice_without_the_sellers_data() {
    let s = shop(None).await;
    sqlx::query("UPDATE organizers SET iban = ''")
        .execute(&s.db)
        .await
        .unwrap();
    let e = orders::place(&s.db, &key(), order(&s, 1, "a@example.test"))
        .await
        .err()
        .unwrap();
    assert_eq!(e.status(), 400, "{}", e.message());
    assert_eq!(used(&s.db).await, 0);
}

/// (kind, order, status) of everything queued, oldest first.
async fn queued(db: &MySqlPool) -> Vec<(String, u64)> {
    sqlx::query_as("SELECT kind, order_id FROM mails ORDER BY id")
        .fetch_all(db)
        .await
        .unwrap()
}

/// Connections whose clock stands at `utc`.
async fn pool_at(url: &str, utc: &str) -> MySqlPool {
    // sqlx sets the session's time zone to UTC.
    let set = format!("SET @@timestamp = UNIX_TIMESTAMP('{utc}')");
    MySqlPoolOptions::new()
        .after_connect(move |c, _| {
            let set = set.clone();
            Box::pin(async move {
                sqlx::raw_sql(AssertSqlSafe(set)).execute(c).await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn order_payment_cancellation_and_expiry_each_queue_their_mail() {
    let s = shop(Some(10)).await;
    let a = orders::place(&s.db, &key(), order(&s, 1, "a@example.test"))
        .await
        .unwrap();
    let b = orders::place(&s.db, &key(), order(&s, 1, "b@example.test"))
        .await
        .unwrap();
    orders::mark_paid(&s.db, &s.owner, a.id).await.unwrap();
    assert!(orders::mark_paid(&s.db, &s.owner, a.id).await.is_err());
    orders::cancel(&s.db, &s.owner, a.id).await.unwrap();
    sqlx::query(
        "UPDATE orders SET reserved_until = UTC_TIMESTAMP() - INTERVAL 1 MINUTE WHERE id = ?",
    )
    .bind(b.id)
    .execute(&s.db)
    .await
    .unwrap();
    orders::expire_due(&s.db).await.unwrap();
    let want = [
        ("order", a.id),
        ("order", b.id),
        ("paid", a.id),
        ("cancelled", a.id),
        ("cancelled", b.id),
    ];
    let got = queued(&s.db).await;
    let got: Vec<(&str, u64)> = got.iter().map(|(k, o)| (k.as_str(), *o)).collect();
    assert_eq!(got, want);
}

#[tokio::test(flavor = "multi_thread")]
async fn reminder_and_day_before_are_queued_once_and_only_when_due() {
    let s = shop(Some(10)).await;
    let open = orders::place(&s.db, &key(), order(&s, 1, "open@example.test"))
        .await
        .unwrap();
    let paid = orders::place(&s.db, &key(), order(&s, 1, "paid@example.test"))
        .await
        .unwrap();
    orders::mark_paid(&s.db, &s.owner, paid.id).await.unwrap();
    sqlx::query("DELETE FROM mails")
        .execute(&s.db)
        .await
        .unwrap();
    // Ordered on 1 March, to be paid by 15 March; the event is on 20 March 2099 at 09:00.
    sqlx::query(
        "UPDATE orders SET created_at = '2099-03-01 10:00', reserved_until = '2099-03-15 10:00'",
    )
    .execute(&s.db)
    .await
    .unwrap();
    sqlx::query("UPDATE events SET starts_at = '2099-03-20 09:00'")
        .execute(&s.db)
        .await
        .unwrap();
    for (now, want) in [
        ("2099-03-12 09:00:00", vec![]),
        ("2099-03-12 11:00:00", vec![("reminder", open.id)]),
        // 08:30 at the venue the day before, then 09:30.
        ("2099-03-19 07:30:00", vec![("reminder", open.id)]),
        (
            "2099-03-19 08:30:00",
            vec![("reminder", open.id), ("day_before", paid.id)],
        ),
        (
            "2099-03-19 09:30:00",
            vec![("reminder", open.id), ("day_before", paid.id)],
        ),
    ] {
        let db = pool_at(&s.url, now).await;
        mails::queue_due(&db).await.unwrap();
        let got = queued(&s.db).await;
        let got: Vec<(&str, u64)> = got.iter().map(|(k, o)| (k.as_str(), *o)).collect();
        assert_eq!(got, want, "{now}");
    }
}

#[tokio::test]
async fn invoice_year_and_date_follow_the_clocks_in_germany_not_utc() {
    let s = shop(None).await;
    let k = key();
    // (UTC, date in Germany, number): New Year in winter time, a midnight in summer time.
    for (utc, date, number) in [
        ("2027-12-31 22:30:00", "20271231", "RE-2027-0001"),
        ("2027-12-31 23:30:00", "20280101", "RE-2028-0001"),
        ("2028-06-30 22:30:00", "20280701", "RE-2028-0002"),
    ] {
        let db = pool_at(&s.url, utc).await;
        let placed = orders::place(&db, &k, order(&s, 1, "a@example.test"))
            .await
            .unwrap();
        let invoice = invoices::of_order(&db, &k, &s.owner, placed.id)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(invoice.number, number, "{utc}");
        let xml = einvoice::xml(&invoice, Profile::Zugferd).unwrap();
        let issued = format!(
            "<ram:IssueDateTime><udt:DateTimeString format=\"102\">{date}</udt:DateTimeString>"
        );
        assert!(xml.contains(&issued), "{utc}: {xml}");
        let csv = invoices::export_csv(&db, &k, &s.owner, 1).await.unwrap();
        let german = format!("{}.{}.{}", &date[6..], &date[4..6], &date[..4]);
        assert!(
            csv.lines()
                .any(|l| l.contains(number) && l.contains(&german)),
            "{utc}: {csv}"
        );
    }
}

#[tokio::test]
async fn a_place_is_held_for_14_days_and_never_past_the_day_before_the_event() {
    let s = shop(None).await;
    // The event starts 2099-03-13 09:00 in Germany (winter time): the day before is 08:00 UTC.
    for (utc, until) in [
        ("2027-03-01 10:00:00", "2027-03-15 10:00:00"),
        ("2099-03-05 10:00:00", "2099-03-12 08:00:00"),
    ] {
        // The shop only takes orders for events that have not started on this clock.
        let db = pool_at(&s.url, utc).await;
        let placed = orders::place(&db, &key(), order(&s, 1, "a@example.test"))
            .await
            .unwrap();
        let got = orders::get(&db, &key(), &s.owner, placed.id).await.unwrap();
        let want = format!("{}Z", until.replace(' ', "T"));
        assert_eq!(got.reserved_until, want, "{utc}");
    }
}

#[tokio::test]
async fn the_payment_deadline_on_the_invoice_is_a_day_in_germany() {
    let s = shop(None).await;
    let k = key();
    // 00:30 on 3 January in Germany: the place is held until 00:30 on 17 January.
    let db = pool_at(&s.url, "2027-01-02 23:30:00").await;
    let placed = orders::place(&db, &k, order(&s, 1, "a@example.test"))
        .await
        .unwrap();
    let invoice = invoices::of_order(&db, &k, &s.owner, placed.id)
        .await
        .unwrap()
        .remove(0);
    assert_eq!(invoice.details.due_date, "2027-01-17");
}
