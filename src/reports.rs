//! Figures about events: sales over time, the comparison with earlier events, campaign links, each person's
//! choice of tiles and the weekly report by mail. Web, assistant and the report read the same numbers.

use crate::accounts::{self, Actor, EVENTS_MANAGE, EVENTS_VIEW, ORDERS_VIEW, clean_name};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::events::{self, Summary, venue_now, venue_time};
use crate::payments::euro;
use crate::shop;
use lettre::message::Mailbox;
use lettre::{AsyncTransport, Message};
use rand::RngCore;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{MySqlPool, Row};

/// The tiles in their usual order; the last two show money and need the right to see orders.
pub const TILES: [&str; 6] = ["sold", "remaining", "comparison", "free", "open", "paid"];
const MONEY_TILES: [&str; 2] = ["open", "paid"];
/// The sales curve starts at most this many days before the event; earlier orders count at its start.
const MAX_DAYS: i64 = 730;
/// How many earlier events are listed for comparison.
const EARLIER: usize = 8;
const MAX_LINKS: i64 = 20;
/// Without the letters and digits that are easily mistaken for each other.
const CODE_LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// The week whose report is due: a new one begins on Monday at 08:00 venue time.
macro_rules! report_week {
    () => {
        concat!("YEARWEEK(", venue_now!(), " - INTERVAL 8 HOUR, 3)")
    };
}

/// Tickets of the orders with the same day of ordering and of ending, both counted in days before the event.
struct Booked {
    ordered: i64,
    ended: Option<i64>,
    quantity: i64,
}

#[derive(Serialize)]
struct Point {
    /// Days before the event.
    days: i64,
    /// Places taken at the end of that day.
    sold: i64,
}

struct History(Vec<Booked>);

impl History {
    fn taken(&self, days: i64) -> i64 {
        self.0
            .iter()
            .filter(|b| b.ordered >= days && b.ended.is_none_or(|ended| ended < days))
            .map(|b| b.quantity)
            .sum()
    }

    fn first(&self) -> i64 {
        self.0.iter().map(|b| b.ordered).max().unwrap_or(0)
    }

    fn series(&self, from: i64, to: i64) -> Vec<Point> {
        (to..=from.max(to))
            .rev()
            .map(|days| Point {
                days,
                sold: self.taken(days),
            })
            .collect()
    }
}

async fn history(db: &MySqlPool, event: u64) -> Result<History> {
    let rows = sqlx::query(concat!(
        "SELECT CAST(GREATEST(DATEDIFF(DATE(e.starts_at), DATE(",
        venue_time!("o.created_at"),
        ")), 0) AS SIGNED) AS ordered, \
         CAST(IF(o.status IN ('cancelled', 'expired'), GREATEST(DATEDIFF(DATE(e.starts_at), DATE(",
        venue_time!("o.closed_at"),
        ")), 0), NULL) AS SIGNED) AS ended, CAST(SUM(i.quantity) AS SIGNED) \
         FROM orders o JOIN events e ON e.id = o.event_id JOIN order_items i ON i.order_id = o.id \
         WHERE o.event_id = ? GROUP BY ordered, ended",
    ))
    .bind(event)
    .fetch_all(db)
    .await?;
    let booked = rows
        .into_iter()
        .map(|r| {
            Ok(Booked {
                ordered: r.try_get(0)?,
                ended: r.try_get(1)?,
                quantity: r.try_get(2)?,
            })
        })
        .collect::<std::result::Result<_, sqlx::Error>>()?;
    Ok(History(booked))
}

/// Days from today (at the venue) to the day of the event; negative once it is over.
async fn days_left(db: &MySqlPool, event: u64) -> Result<i64> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT CAST(DATEDIFF(DATE(starts_at), DATE(",
        venue_now!(),
        ")) AS SIGNED) FROM events WHERE id = ?"
    ))
    .bind(event)
    .fetch_one(db)
    .await?)
}

#[derive(Serialize)]
struct Money {
    open_cents: i64,
    open_orders: i64,
    paid_cents: i64,
    paid_orders: i64,
}

async fn money(db: &MySqlPool, event: u64) -> Result<Money> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT status, COUNT(*), CAST(SUM(total_cents) AS SIGNED) FROM orders \
         WHERE event_id = ? AND status IN ('reserved', 'paid') AND total_cents > 0 GROUP BY status",
    )
    .bind(event)
    .fetch_all(db)
    .await?;
    let of = |status: &str| {
        rows.iter()
            .find(|r| r.0 == status)
            .map_or((0, 0), |r| (r.1, r.2))
    };
    let ((open_orders, open_cents), (paid_orders, paid_cents)) = (of("reserved"), of("paid"));
    Ok(Money {
        open_cents,
        open_orders,
        paid_cents,
        paid_orders,
    })
}

#[derive(Serialize, Clone)]
struct Earlier {
    id: u64,
    name: String,
    starts_at: String,
    capacity: Option<i64>,
    /// Places taken in the end (or today, if it is still to come).
    sold: i64,
    /// Places taken as many days before it as are left now.
    sold_same_time: i64,
}

fn earlier_row(e: &Summary, history: &History, end: i64, left: i64) -> Earlier {
    Earlier {
        id: e.id,
        name: e.name.clone(),
        starts_at: e.starts_at.clone(),
        capacity: e.capacity,
        sold: history.taken(end),
        sold_same_time: history.taken(left.max(0)),
    }
}

/// What is known about one event, compared with the events before it.
struct Figures {
    left: i64,
    history: History,
    sold: i64,
    /// Change in the last seven days; none once the event is over.
    week: Option<i64>,
    earlier: Vec<Earlier>,
    /// The one drawn against this event, with its history and the day its curve ends.
    comparison: Option<(Earlier, History, i64)>,
}

/// `published` are the published events the person may see; `compare`: none picks the latest earlier one with
/// orders, 0 picks none.
async fn figures(
    db: &MySqlPool,
    published: &[Summary],
    event: &Summary,
    compare: Option<u64>,
) -> Result<Figures> {
    let left = days_left(db, event.id).await?;
    let history_of_event = history(db, event.id).await?;
    let mut before: Vec<&Summary> = published
        .iter()
        .filter(|e| e.starts_at < event.starts_at)
        .collect();
    before.sort_by(|a, b| b.starts_at.cmp(&a.starts_at));
    if let Some(wanted) = compare.filter(|id| *id != 0)
        && !before.iter().any(|e| e.id == wanted)
    {
        return Err(Error::Invalid(
            "Zum Vergleich eignet sich nur eine veröffentlichte Veranstaltung davor.",
        ));
    }
    let mut earlier = Vec::new();
    let mut comparison = None;
    for (i, other) in before.into_iter().enumerate() {
        let wanted = compare == Some(other.id);
        if i >= EARLIER && !wanted {
            continue;
        }
        let history = history(db, other.id).await?;
        let end = days_left(db, other.id).await?.max(0);
        let row = earlier_row(other, &history, end, left);
        if i < EARLIER {
            earlier.push(row.clone());
        }
        let chosen = wanted || (compare.is_none() && comparison.is_none() && !history.0.is_empty());
        if chosen {
            comparison = Some((row, history, end));
        }
    }
    let end = left.max(0);
    Ok(Figures {
        left,
        sold: history_of_event.taken(end),
        week: (!event.past).then(|| history_of_event.taken(end) - history_of_event.taken(end + 7)),
        history: history_of_event,
        earlier,
        comparison,
    })
}

async fn published(db: &MySqlPool, actor: &Actor, organizer: u64) -> Result<Vec<Summary>> {
    let mut events = events::list(db, actor, organizer).await?;
    events.retain(|e| e.status == "published");
    Ok(events)
}

/// The person's tiles in their own order, and those of them that take two places.
async fn chosen_tiles(
    db: &MySqlPool,
    user: u64,
    available: &[&'static str],
) -> Result<(Vec<&'static str>, Vec<&'static str>)> {
    let stored: Option<(String, String)> =
        sqlx::query_as("SELECT tiles, wide FROM user_tiles WHERE user_id = ?")
            .bind(user)
            .fetch_optional(db)
            .await?;
    let (tiles, wide) = stored.unwrap_or_default();
    let mut chosen: Vec<&'static str> = tiles
        .split(',')
        .filter_map(|s| available.iter().copied().find(|t| *t == s))
        .collect();
    // Nothing of the choice is left, for example after a right was taken away: show everything.
    if chosen.is_empty() {
        chosen = available.to_vec();
    }
    let wide = chosen
        .iter()
        .copied()
        .filter(|t| wide.split(',').any(|s| s == *t))
        .collect();
    Ok((chosen, wide))
}

async fn links(
    db: &MySqlPool,
    public_url: &str,
    organizer: u64,
    event: u64,
    money: bool,
) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT l.id, l.name, l.code, \
         (SELECT COUNT(*) FROM orders o WHERE o.campaign_id = l.id AND o.status IN ('reserved', 'paid')), \
         (SELECT CAST(COALESCE(SUM(i.quantity), 0) AS SIGNED) FROM orders o JOIN order_items i ON i.order_id = o.id \
          WHERE o.campaign_id = l.id AND o.status IN ('reserved', 'paid')), \
         (SELECT CAST(COALESCE(SUM(o.total_cents), 0) AS SIGNED) FROM orders o \
          WHERE o.campaign_id = l.id AND o.status IN ('reserved', 'paid')) \
         FROM campaign_links l WHERE l.event_id = ? ORDER BY l.id",
    )
    .bind(event)
    .fetch_all(db)
    .await?;
    let base = link_base(db, public_url, organizer, event).await?;
    rows.into_iter()
        .map(|r| {
            let code: String = r.try_get(2)?;
            let cents: i64 = r.try_get(5)?;
            Ok(json!({
                "id": r.try_get::<u64, _>(0)?,
                "name": r.try_get::<String, _>(1)?,
                "url": format!("{base}{code}"),
                "code": code,
                "orders": r.try_get::<i64, _>(3)?,
                "tickets": r.try_get::<i64, _>(4)?,
                "cents": money.then_some(cents),
            }))
        })
        .collect()
}

/// The address of the event in the shop, up to where the code of a link goes.
async fn link_base(db: &MySqlPool, public_url: &str, organizer: u64, event: u64) -> Result<String> {
    let domain: String =
        sqlx::query_scalar("SELECT COALESCE(shop_domain, '') FROM organizers WHERE id = ?")
            .bind(organizer)
            .fetch_one(db)
            .await?;
    let shop = shop::shop_url(public_url, organizer, &domain);
    let hash = if shop.contains("#/") { "/" } else { "#/" };
    Ok(format!("{shop}{hash}event/{event}?k="))
}

/// Everything the page "Auswertungen" shows. `event`: none picks the next one.
pub async fn read(
    db: &MySqlPool,
    config: &Config,
    actor: &Actor,
    organizer: u64,
    event: Option<u64>,
    compare: Option<u64>,
) -> Result<Value> {
    let published = published(db, actor, organizer).await?;
    // The list is ordered with the next event first, then past ones, latest first.
    let selected = match event {
        Some(id) => Some(
            published
                .iter()
                .find(|e| e.id == id)
                .ok_or(Error::NotFound)?,
        ),
        None => published.first(),
    };
    let sees_money = actor.may(organizer, selected.map(|e| e.id), ORDERS_VIEW);
    let available: Vec<&'static str> = TILES
        .iter()
        .copied()
        .filter(|t| sees_money || !MONEY_TILES.contains(t))
        .collect();
    let weekly: Option<u64> = sqlx::query_scalar(
        "SELECT user_id FROM report_subscriptions WHERE user_id = ? AND organizer_id = ?",
    )
    .bind(actor.user_id)
    .bind(organizer)
    .fetch_optional(db)
    .await?;
    let (tiles, wide) = chosen_tiles(db, actor.user_id, &available).await?;
    let mut report = json!({
        "events": published
            .iter()
            .map(|e| json!({"id": e.id, "name": e.name, "starts_at": e.starts_at, "past": e.past}))
            .collect::<Vec<_>>(),
        "event": null,
        "comparison": null,
        "earlier": [],
        "tiles": tiles,
        "wide": wide,
        "available": available,
        "links": [],
        "manage": false,
        "weekly": {"enabled": weekly.is_some(), "configured": config.mail.is_some()},
    });
    let Some(selected) = selected else {
        return Ok(report);
    };
    let f = figures(db, &published, selected, compare).await?;
    let end = f.left.max(0);
    let other_first = f.comparison.as_ref().map_or(0, |c| c.1.first());
    let from = f
        .history
        .first()
        .max(other_first)
        .max(end)
        .min(MAX_DAYS.max(end));
    let money = match sees_money {
        true => Some(money(db, selected.id).await?),
        false => None,
    };
    report["event"] = json!({
        "id": selected.id,
        "name": selected.name,
        "starts_at": selected.starts_at,
        "past": selected.past,
        "days_left": f.left,
        "sold": f.sold,
        "capacity": selected.capacity,
        "week": f.week,
        "series": f.history.series(from, end),
        "money": money,
    });
    if let Some((row, history, other_end)) = &f.comparison {
        let mut comparison = json!(row);
        comparison["series"] = json!(history.series(from, *other_end));
        report["comparison"] = comparison;
    }
    report["earlier"] = json!(f.earlier);
    report["links"] =
        json!(links(db, &config.public_url, organizer, selected.id, sees_money).await?);
    report["manage"] = json!(actor.may(organizer, Some(selected.id), EVENTS_MANAGE));
    Ok(report)
}

/// Keeps which tiles this person sees, in which order, and which of them take two places.
pub async fn save_tiles(
    db: &MySqlPool,
    actor: &Actor,
    tiles: &[String],
    wide: &[String],
) -> Result<()> {
    if !actor.has_anywhere(EVENTS_VIEW) {
        return Err(Error::Forbidden("Dafür fehlt Ihnen das Recht."));
    }
    if tiles.is_empty() {
        return Err(Error::Invalid("Bitte wählen Sie mindestens eine Kachel."));
    }
    if tiles
        .iter()
        .chain(wide)
        .any(|t| !TILES.contains(&t.as_str()))
    {
        return Err(Error::Invalid("Diese Kachel gibt es nicht."));
    }
    let mut kept: Vec<&str> = Vec::new();
    for tile in tiles {
        if !kept.contains(&tile.as_str()) {
            kept.push(tile);
        }
    }
    let wide: Vec<&str> = kept
        .iter()
        .copied()
        .filter(|t| wide.iter().any(|w| w == t))
        .collect();
    sqlx::query("REPLACE INTO user_tiles (user_id, tiles, wide) VALUES (?, ?, ?)")
        .bind(actor.user_id)
        .bind(kept.join(","))
        .bind(wide.join(","))
        .execute(db)
        .await?;
    Ok(())
}

/// (organizer, status) of an event whose links the actor may change.
async fn managed(db: &MySqlPool, actor: &Actor, event: u64) -> Result<(u64, String)> {
    let (organizer, status): (u64, String) =
        sqlx::query_as("SELECT organizer_id, status FROM events WHERE id = ?")
            .bind(event)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    if !actor.may(organizer, Some(event), EVENTS_VIEW) {
        return Err(Error::NotFound);
    }
    actor.require_in(organizer, Some(event), EVENTS_MANAGE)?;
    Ok((organizer, status))
}

pub async fn create_link(
    db: &MySqlPool,
    public_url: &str,
    actor: &Actor,
    event: u64,
    name: &str,
) -> Result<Value> {
    let (organizer, status) = managed(db, actor, event).await?;
    if status != "published" {
        return Err(Error::Invalid(
            "Links gibt es, sobald die Veranstaltung veröffentlicht ist.",
        ));
    }
    let name = clean_name(name, 60).map_err(|e| e.at("name"))?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM campaign_links WHERE event_id = ?")
        .bind(event)
        .fetch_one(db)
        .await?;
    if count >= MAX_LINKS {
        return Err(Error::Invalid(
            "Mehr als 20 Links je Veranstaltung sind nicht möglich.",
        ));
    }
    let mut random = [0u8; 8];
    rand::rng().fill_bytes(&mut random);
    let code: String = random
        .iter()
        .map(|b| char::from(CODE_LETTERS[usize::from(*b) % CODE_LETTERS.len()]))
        .collect();
    let done = sqlx::query(
        "INSERT INTO campaign_links (event_id, name, code, created_at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(event)
    .bind(name)
    .bind(&code)
    .execute(db)
    .await;
    let id = match done {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(name_taken());
        }
        done => done?.last_insert_id(),
    };
    let base = link_base(db, public_url, organizer, event).await?;
    Ok(json!({"id": id, "name": name, "code": code, "url": format!("{base}{code}")}))
}

/// Gives a link another name; address and count stay.
pub async fn rename_link(db: &MySqlPool, actor: &Actor, id: u64, name: &str) -> Result<()> {
    manage_link(db, actor, id).await?;
    let name = clean_name(name, 60).map_err(|e| e.at("name"))?;
    let done = sqlx::query("UPDATE campaign_links SET name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(db)
        .await;
    match done {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(name_taken()),
        done => Ok(done.map(|_| ())?),
    }
}

fn name_taken() -> Error {
    Error::Invalid("Einen Link mit diesem Namen gibt es schon.").at("name")
}

async fn manage_link(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    let event: u64 = sqlx::query_scalar("SELECT event_id FROM campaign_links WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound)?;
    managed(db, actor, event).await?;
    Ok(())
}

/// Removes a link and its count; the orders themselves stay.
pub async fn delete_link(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    manage_link(db, actor, id).await?;
    sqlx::query("DELETE FROM campaign_links WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

// ---- Weekly report --------------------------------------------------------------------------------------------

/// Switches the own weekly report of one organizer on or off. The first one comes the Monday after.
pub async fn set_weekly(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    enabled: bool,
) -> Result<()> {
    if !actor.rights_within(organizer).contains(&EVENTS_VIEW) {
        return Err(Error::Forbidden(
            "Für diesen Veranstalter sind Sie nicht freigeschaltet.",
        ));
    }
    if enabled {
        sqlx::query(concat!(
            "INSERT INTO report_subscriptions (user_id, organizer_id, week, next_at) \
             SELECT ?, id, ",
            report_week!(),
            ", UTC_TIMESTAMP() FROM organizers WHERE id = ? ON DUPLICATE KEY UPDATE week = report_subscriptions.week"
        ))
        .bind(actor.user_id)
        .bind(organizer)
        .execute(db)
        .await?;
    } else {
        sqlx::query("DELETE FROM report_subscriptions WHERE user_id = ? AND organizer_id = ?")
            .bind(actor.user_id)
            .bind(organizer)
            .execute(db)
            .await?;
    }
    Ok(())
}

/// Takes the next report that is due; if this replica dies, another one takes it again an hour later.
async fn claim(db: &MySqlPool) -> Result<Option<(u64, u64)>> {
    loop {
        let found: Option<(u64, u64)> = sqlx::query_as(concat!(
            "SELECT user_id, organizer_id FROM report_subscriptions WHERE next_at <= UTC_TIMESTAMP() AND week < ",
            report_week!(),
            " LIMIT 1"
        ))
        .fetch_optional(db)
        .await?;
        let Some((user, organizer)) = found else {
            return Ok(None);
        };
        let taken = sqlx::query(
            "UPDATE report_subscriptions SET next_at = UTC_TIMESTAMP() + INTERVAL 1 HOUR \
             WHERE user_id = ? AND organizer_id = ? AND next_at <= UTC_TIMESTAMP()",
        )
        .bind(user)
        .bind(organizer)
        .execute(db)
        .await?;
        if taken.rows_affected() == 1 {
            return Ok(Some((user, organizer)));
        }
    }
}

async fn done(db: &MySqlPool, user: u64, organizer: u64) -> Result<()> {
    sqlx::query(concat!(
        "UPDATE report_subscriptions SET week = ",
        report_week!(),
        " WHERE user_id = ? AND organizer_id = ?"
    ))
    .bind(user)
    .bind(organizer)
    .execute(db)
    .await?;
    Ok(())
}

fn tickets(n: i64) -> String {
    if n == 1 {
        "1 Karte".into()
    } else {
        format!("{n} Karten")
    }
}

/// The text of a report, or none when there is nothing to report to this person.
async fn text(
    db: &MySqlPool,
    public_url: &str,
    actor: &Actor,
    organizer: u64,
    name: &str,
) -> Result<Option<String>> {
    if !actor.rights_within(organizer).contains(&EVENTS_VIEW) {
        return Ok(None);
    }
    let published = published(db, actor, organizer).await?;
    let mut blocks = Vec::new();
    for event in published.iter().filter(|e| !e.past).take(10) {
        let f = figures(db, &published, event, None).await?;
        let day = &event.starts_at;
        let mut lines = vec![format!(
            "{} am {}.{}.{} ({})",
            event.name,
            &day[8..10],
            &day[5..7],
            &day[..4],
            match f.left {
                1 => "noch 1 Tag".to_string(),
                n if n <= 0 => "heute".to_string(),
                n => format!("noch {n} Tage"),
            }
        )];
        let of = event
            .capacity
            .map_or(String::new(), |c| format!(" von {c}"));
        let week = f.week.map_or(String::new(), |w| {
            format!(" ({w:+} in den letzten 7 Tagen)")
        });
        lines.push(format!("Verkauft: {}{of} Karten{week}", f.sold));
        if let Some((other, ..)) = &f.comparison {
            lines.push(format!(
                "Zum Vergleich: {} hatte zur gleichen Zeit {}",
                other.name,
                tickets(other.sold_same_time)
            ));
        }
        if actor.may(organizer, Some(event.id), ORDERS_VIEW) {
            let m = money(db, event.id).await?;
            let orders = if m.open_orders == 1 {
                "Bestellung"
            } else {
                "Bestellungen"
            };
            lines.push(format!(
                "Noch nicht bezahlt: {} ({} {orders})",
                euro(m.open_cents),
                m.open_orders
            ));
        }
        blocks.push(lines.join("\n"));
    }
    if blocks.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "Hallo {name},\n\nso steht es um Ihre nächsten Veranstaltungen:\n\n{}\n\n\
         Alle Zahlen: {public_url}/#/reports\n\n\
         Diesen Wochenbericht haben Sie selbst eingeschaltet. Unter „Auswertungen“ schalten Sie ihn wieder ab.\n",
        blocks.join("\n\n")
    )))
}

/// Sends the reports that are due. Does nothing without a mail server.
pub async fn send_weekly(db: &MySqlPool, config: &Config) -> Result<()> {
    let Some(mail) = &config.mail else {
        return Ok(());
    };
    while let Some((user, organizer)) = claim(db).await? {
        let person: Option<(String, String, bool)> =
            sqlx::query_as("SELECT name, email, disabled FROM users WHERE id = ?")
                .bind(user)
                .fetch_optional(db)
                .await?;
        let organizer_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM organizers WHERE id = ?")
                .bind(organizer)
                .fetch_optional(db)
                .await?;
        let (Some((name, email, false)), Some(organizer_name)) = (person, organizer_name) else {
            done(db, user, organizer).await?;
            continue;
        };
        let actor = accounts::actor(db, user).await?;
        let Some(body) = text(db, &config.public_url, &actor, organizer, &name).await? else {
            done(db, user, organizer).await?;
            continue;
        };
        let message = email.parse().ok().and_then(|to| {
            Message::builder()
                .from(Mailbox::new(
                    Some(organizer_name.clone()),
                    mail.from.email.clone(),
                ))
                .to(Mailbox::new(Some(name.replace(char::is_control, " ")), to))
                .subject(format!("Wochenbericht: {organizer_name}"))
                .header(lettre::message::header::ContentType::TEXT_PLAIN)
                .body(body)
                .ok()
        });
        let Some(message) = message else {
            tracing::warn!(user, "weekly report not built");
            done(db, user, organizer).await?;
            continue;
        };
        match mail.transport.send(message).await {
            Ok(_) => done(db, user, organizer).await?,
            // The server's answer may name the recipient, so only its code is logged.
            Err(e) => {
                let code = e.status().map(|c| c.to_string()).unwrap_or_default();
                tracing::warn!(user, code, "weekly report not sent");
                if e.is_permanent() {
                    done(db, user, organizer).await?;
                }
            }
        }
    }
    Ok(())
}
