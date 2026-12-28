//! Buyer accounts. An account belongs to one organizer and to one email address, which only counts once its
//! owner has used a sign-in mail; there is no password. Orders are found by that address, or, for orders placed
//! for a company, by membership. Personal data is stored encrypted.

use crate::auth::{self, brake, digest};
use crate::config::Config;
use crate::crypto::DataKey;
use crate::error::{Error, Result};
use crate::mail_text::{self, Frame};
use crate::{invoices, mails, orders, passkeys, shop, tickets};
use lettre::message::{Mailbox, MultiPart};
use lettre::{AsyncTransport, Message};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{MySqlConnection, MySqlPool, Row};

/// Minutes a sign-in mail is good for.
const LOGIN_MINUTES: u32 = 15;
/// Sign-in mails one address can have waiting.
const LOGINS_PER_ADDRESS: i64 = 5;
/// Wrong codes before a sign-in mail stops working.
const CODE_ATTEMPTS: u32 = 5;
/// How long after signing in a passkey can be added.
const FRESH_MINUTES: u32 = 15;
const COMPANIES_PER_PERSON: i64 = 20;
const MEMBERS_PER_COMPANY: i64 = 200;

const EMAIL_FIELD: &str = "customer_email";
const PROFILE_FIELD: &str = "customer_profile";
const COMPANY_FIELD: &str = "company_profile";
const LOGIN_FIELD: &str = "login_email";

const BAD_LINK: Error = Error::Invalid(
    "Dieser Link ist abgelaufen oder wurde schon benutzt. Bitte fordern Sie eine neue E-Mail an.",
);
const BAD_CODE: Error = Error::Invalid(
    "Der Code passt nicht oder ist abgelaufen. Nach einigen falschen Versuchen brauchen Sie eine neue E-Mail.",
);
const NOT_ADMIN: Error = Error::Forbidden("Das darf nur, wer die Firma verwaltet.");
const NEEDS_ADMIN: Error = Error::Invalid(
    "Jemand muss die Firma verwalten. Geben Sie zuerst einer anderen Person diese Aufgabe.",
);

/// Name and postal address, of a person or a company.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Address {
    pub name: String,
    pub street: String,
    pub postal_code: String,
    pub city: String,
}

impl Address {
    /// Trimmed and within the limits an order has; `complete`: nothing may be missing.
    fn clean(&self, complete: bool) -> Result<Address> {
        let line = |value: &str, max: usize, field: &'static str, message: &'static str| {
            let value = value.trim();
            if (complete && value.is_empty())
                || value.chars().count() > max
                || value.chars().any(char::is_control)
            {
                return Err(Error::Invalid(message).at(field));
            }
            Ok(value.to_string())
        };
        Ok(Address {
            name: line(&self.name, 100, "name", "Bitte geben Sie den Namen an.")?,
            street: line(
                &self.street,
                200,
                "street",
                "Bitte geben Sie Straße und Hausnummer an.",
            )?,
            postal_code: line(
                &self.postal_code,
                12,
                "postal_code",
                "Bitte geben Sie die Postleitzahl an.",
            )?,
            city: line(&self.city, 100, "city", "Bitte geben Sie den Ort an.")?,
        })
    }
}

fn seal(key: &DataKey, organizer: u64, field: &str, address: &Address) -> Result<Vec<u8>> {
    let text = serde_json::to_string(address)
        .map_err(|_| Error::Invalid("Die Angaben ließen sich nicht speichern."))?;
    key.encrypt(organizer, field, &text)
}

fn open(key: &DataKey, organizer: u64, field: &str, sealed: Option<Vec<u8>>) -> Result<Address> {
    let Some(sealed) = sealed else {
        return Ok(Address::default());
    };
    serde_json::from_str(&key.decrypt(organizer, field, &sealed)?)
        .map_err(|_| Error::Invalid("Die Angaben ließen sich nicht lesen."))
}

/// A signed-in buyer.
pub struct Session {
    pub id: u64,
    pub organizer: u64,
    /// Proven by a sign-in mail.
    pub email: String,
    pub csrf: String,
    /// Signed in within the last quarter of an hour.
    pub fresh: bool,
    token_hash: String,
}

/// The session of a cookie, if it is one of this organizer.
pub async fn session(
    db: &MySqlPool,
    key: &DataKey,
    organizer: u64,
    token: &str,
) -> Result<Session> {
    let hash = digest(token);
    let row = sqlx::query(
        "SELECT c.id, c.email, s.csrf, CAST(s.signed_in_at > UTC_TIMESTAMP() - INTERVAL ? MINUTE AS SIGNED) \
         FROM customer_sessions s JOIN customers c ON c.id = s.customer_id \
         WHERE s.token_hash = ? AND c.organizer_id = ? AND s.expires_at > UTC_TIMESTAMP() \
         AND s.last_seen > UTC_TIMESTAMP() - INTERVAL 7 DAY",
    )
    .bind(FRESH_MINUTES)
    .bind(&hash)
    .bind(organizer)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotSignedIn)?;
    sqlx::query("UPDATE customer_sessions SET last_seen = UTC_TIMESTAMP() WHERE token_hash = ?")
        .bind(&hash)
        .execute(db)
        .await?;
    Ok(Session {
        id: row.try_get(0)?,
        organizer,
        email: key.decrypt(organizer, EMAIL_FIELD, &row.try_get::<Vec<u8>, _>(1)?)?,
        csrf: row.try_get(2)?,
        fresh: row.try_get::<i64, _>(3)? != 0,
        token_hash: hash,
    })
}

/// New session: (cookie value, CSRF token).
pub async fn start_session(db: &MySqlPool, customer: u64) -> Result<(String, String)> {
    let (token, csrf) = (auth::secret(), auth::secret());
    sqlx::query("DELETE FROM customer_sessions WHERE expires_at < UTC_TIMESTAMP()")
        .execute(db)
        .await?;
    sqlx::query(
        "INSERT INTO customer_sessions (token_hash, customer_id, csrf, signed_in_at, last_seen, expires_at) \
         VALUES (?, ?, ?, UTC_TIMESTAMP(), UTC_TIMESTAMP(), UTC_TIMESTAMP() + INTERVAL 30 DAY)",
    )
    .bind(digest(&token))
    .bind(customer)
    .bind(&csrf)
    .execute(db)
    .await?;
    Ok((token, csrf))
}

pub async fn sign_out(db: &MySqlPool, session: &Session) -> Result<()> {
    sqlx::query("DELETE FROM customer_sessions WHERE token_hash = ?")
        .bind(&session.token_hash)
        .execute(db)
        .await?;
    Ok(())
}

// ---- Sign-in by mail -----------------------------------------------------------------------------------------

struct Organizer {
    name: String,
    contact_email: String,
    imprint_url: String,
    privacy_url: String,
    /// Where the organizer's shop is, ready for a route to be appended.
    shop: String,
}

async fn organizer(db: &MySqlPool, config: &Config, id: u64) -> Result<Organizer> {
    let (name, contact_email, imprint_url, privacy_url, domain): (
        String,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT name, contact_email, imprint_url, privacy_url, COALESCE(shop_domain, '') FROM organizers \
         WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    let url = shop::shop_url(&config.public_url, id, &domain);
    let hash = if url.contains("#/") { "/" } else { "#/" };
    Ok(Organizer {
        name,
        contact_email,
        imprint_url,
        privacy_url,
        shop: format!("{url}{hash}"),
    })
}

/// Sends a mail of the account right away: its content is only good for a short time.
async fn send(
    config: &Config,
    from: &Organizer,
    to: &str,
    subject: &str,
    title: &str,
    text: String,
) -> Result<()> {
    let mail = config.mail.as_ref().ok_or(Error::Invalid(
        "Der Mailversand ist hier noch nicht eingerichtet.",
    ))?;
    let failed = || {
        Error::Invalid(
            "Die E-Mail ließ sich nicht verschicken. Bitte versuchen Sie es später noch einmal.",
        )
    };
    let frame = Frame {
        organizer: &from.name,
        event: title,
        paper: "mint",
        imprint_url: &from.imprint_url,
        privacy_url: &from.privacy_url,
    };
    let html = mail_text::html(&frame, &text);
    let mut message = Message::builder()
        .from(Mailbox::new(
            Some(from.name.clone()),
            mail.from.email.clone(),
        ))
        .to(Mailbox::new(None, to.parse().map_err(|_| failed())?))
        .subject(subject.replace(char::is_control, " "));
    if let Ok(reply_to) = from.contact_email.parse() {
        message = message.reply_to(Mailbox::new(Some(from.name.clone()), reply_to));
    }
    let message = message
        .multipart(MultiPart::alternative_plain_html(text, html))
        .map_err(|_| failed())?;
    mail.transport.send(message).await.map_err(|e| {
        // The server's answer may name the recipient, so only its code is logged.
        let code = e.status().map(|c| c.to_string()).unwrap_or_default();
        tracing::warn!(code, "account mail not sent");
        failed()
    })?;
    Ok(())
}

/// Mails a link and a code to the address, whether or not it has an account, so nobody learns which have one.
/// Returns what binds the code to the browser that asked.
pub async fn request_login(
    db: &MySqlPool,
    config: &Config,
    ip: &str,
    organizer_id: u64,
    email: &str,
) -> Result<String> {
    let email = orders::mail_address(email).map_err(|e| e.at("email"))?;
    let from = organizer(db, config, organizer_id).await?;
    if config.mail.is_none() {
        return Err(Error::Invalid(
            "Die Anmeldung per E-Mail ist hier noch nicht eingerichtet.",
        ));
    }
    let lookup = config.data_key.lookup(organizer_id, email);
    brake::attempt(db, ip, &format!("customer {organizer_id} {email}")).await?;
    sqlx::query("DELETE FROM customer_logins WHERE expires_at < UTC_TIMESTAMP()")
        .execute(db)
        .await?;
    let (request, token) = (auth::secret(), auth::secret());
    let code = format!("{:06}", rand::rng().random_range(0..1_000_000u32));
    // Written first and counted after, so requests at the same time see each other.
    let id = sqlx::query(
        "INSERT INTO customer_logins (organizer_id, request_hash, token_hash, code_hash, email, email_lookup, \
         expires_at) VALUES (?, ?, ?, ?, ?, ?, UTC_TIMESTAMP() + INTERVAL ? MINUTE)",
    )
    .bind(organizer_id)
    .bind(digest(&request))
    .bind(digest(&token))
    .bind(digest(&format!("{request}:{code}")))
    .bind(config.data_key.encrypt(organizer_id, LOGIN_FIELD, email)?)
    .bind(lookup.as_slice())
    .bind(LOGIN_MINUTES)
    .execute(db)
    .await?
    .last_insert_id();
    let drop = async || -> Result<()> {
        sqlx::query("DELETE FROM customer_logins WHERE id = ?")
            .bind(id)
            .execute(db)
            .await?;
        Ok(())
    };
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM customer_logins WHERE organizer_id = ? AND email_lookup = ?",
    )
    .bind(organizer_id)
    .bind(lookup.as_slice())
    .fetch_one(db)
    .await?;
    if waiting > LOGINS_PER_ADDRESS {
        drop().await?;
        return Err(Error::TooManyAttempts);
    }
    let text = format!(
        "Guten Tag,\n\nIhr Code für die Anmeldung bei {name}: {code}\n\nOder melden Sie sich mit diesem Link an:\n\
         {shop}account/login/{token}\n\nCode und Link gelten {LOGIN_MINUTES} Minuten und nur einmal. Wenn Sie \
         das nicht angefordert haben, müssen Sie nichts tun.",
        name = from.name,
        shop = from.shop,
    );
    let subject = format!("Ihre Anmeldung bei {}", from.name);
    if let Err(e) = send(config, &from, email, &subject, "Anmelden", text).await {
        drop().await?;
        return Err(e);
    }
    Ok(request)
}

/// Uses up a sign-in mail and returns the account of its address, which is proven now.
async fn redeem(db: &MySqlPool, key: &DataKey, organizer: u64, id: u64) -> Result<Option<u64>> {
    let row = sqlx::query("SELECT email, email_lookup FROM customer_logins WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else { return Ok(None) };
    // Only one of two attempts at the same time removes it.
    let taken = sqlx::query("DELETE FROM customer_logins WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    if taken.rows_affected() == 0 {
        return Ok(None);
    }
    let email = key.decrypt(organizer, LOGIN_FIELD, &row.try_get::<Vec<u8>, _>(0)?)?;
    let lookup: Vec<u8> = row.try_get(1)?;
    sqlx::query(
        "INSERT INTO customers (organizer_id, email, email_lookup, verified_at, created_at) \
         VALUES (?, ?, ?, UTC_TIMESTAMP(), UTC_TIMESTAMP()) \
         ON DUPLICATE KEY UPDATE verified_at = COALESCE(verified_at, UTC_TIMESTAMP())",
    )
    .bind(organizer)
    .bind(key.encrypt(organizer, EMAIL_FIELD, &email)?)
    .bind(&lookup)
    .execute(db)
    .await?;
    Ok(Some(
        sqlx::query_scalar("SELECT id FROM customers WHERE organizer_id = ? AND email_lookup = ?")
            .bind(organizer)
            .bind(&lookup)
            .fetch_one(db)
            .await?,
    ))
}

pub async fn login_by_link(
    db: &MySqlPool,
    key: &DataKey,
    organizer: u64,
    token: &str,
) -> Result<u64> {
    let id: u64 = sqlx::query_scalar(
        "SELECT id FROM customer_logins WHERE token_hash = ? AND organizer_id = ? AND expires_at > UTC_TIMESTAMP()",
    )
    .bind(digest(token))
    .bind(organizer)
    .fetch_optional(db)
    .await?
    .ok_or(BAD_LINK)?;
    redeem(db, key, organizer, id).await?.ok_or(BAD_LINK)
}

pub async fn login_by_code(
    db: &MySqlPool,
    key: &DataKey,
    organizer: u64,
    request: &str,
    code: &str,
) -> Result<u64> {
    let hash = digest(request);
    // Counted before the code is compared, so guesses at the same time cannot slip through.
    let counted = sqlx::query(
        "UPDATE customer_logins SET attempts = attempts + 1 WHERE request_hash = ? AND organizer_id = ? \
         AND attempts < ? AND expires_at > UTC_TIMESTAMP()",
    )
    .bind(&hash)
    .bind(organizer)
    .bind(CODE_ATTEMPTS)
    .execute(db)
    .await?;
    if counted.rows_affected() == 0 {
        return Err(BAD_CODE);
    }
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let id: u64 = sqlx::query_scalar(
        "SELECT id FROM customer_logins WHERE request_hash = ? AND code_hash = ?",
    )
    .bind(&hash)
    .bind(digest(&format!("{request}:{code}")))
    .fetch_optional(db)
    .await?
    .ok_or(BAD_CODE)?;
    redeem(db, key, organizer, id).await?.ok_or(BAD_CODE)
}

// ---- Own data ------------------------------------------------------------------------------------------------

/// What the account page shows about the person.
pub async fn view(db: &MySqlPool, key: &DataKey, s: &Session) -> Result<Value> {
    let row = sqlx::query(
        "SELECT c.profile, c.newsletter OR EXISTS (SELECT 1 FROM orders o WHERE o.organizer_id = c.organizer_id \
         AND o.email_lookup = c.email_lookup AND o.newsletter), g.name FROM customers c \
         LEFT JOIN customer_groups g ON g.id = c.group_id WHERE c.id = ?",
    )
    .bind(s.id)
    .fetch_one(db)
    .await?;
    let profile = open(key, s.organizer, PROFILE_FIELD, row.try_get(0)?)?;
    Ok(json!({
        "email": s.email,
        "name": profile.name,
        "street": profile.street,
        "postal_code": profile.postal_code,
        "city": profile.city,
        // Given in the account or while ordering with this address.
        "newsletter": row.try_get::<i64, _>(1)? != 0,
        "group": row.try_get::<Option<String>, _>(2)?,
        "csrf": s.csrf,
        "fresh": s.fresh,
        "companies": companies(db, key, s).await?,
        "passkeys": passkeys::list(db, &passkeys::BUYERS, s.id).await?,
    }))
}

#[derive(Deserialize)]
pub struct Profile {
    #[serde(flatten)]
    pub address: Address,
    #[serde(default)]
    pub newsletter: bool,
}

pub async fn save_profile(db: &MySqlPool, key: &DataKey, s: &Session, new: &Profile) -> Result<()> {
    let address = new.address.clean(false)?;
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE customers SET profile = ?, newsletter = ? WHERE id = ?")
        .bind(seal(key, s.organizer, PROFILE_FIELD, &address)?)
        .bind(new.newsletter)
        .bind(s.id)
        .execute(&mut *tx)
        .await?;
    if !new.newsletter {
        withdraw_consent(&mut tx, s.organizer, &key.lookup(s.organizer, &s.email)).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// News are no longer wanted: that holds for the consent of every order of the address as well.
async fn withdraw_consent(c: &mut MySqlConnection, organizer: u64, lookup: &[u8]) -> Result<()> {
    sqlx::query("UPDATE orders SET newsletter = FALSE WHERE organizer_id = ? AND email_lookup = ?")
        .bind(organizer)
        .bind(lookup)
        .execute(c)
        .await?;
    Ok(())
}

/// The first order fills an empty profile; a consent given while ordering is remembered.
pub(crate) async fn ordered(
    db: &MySqlPool,
    key: &DataKey,
    s: &Session,
    given: &Address,
    newsletter: bool,
) -> Result<()> {
    if let Ok(address) = given.clean(false) {
        sqlx::query("UPDATE customers SET profile = ? WHERE id = ? AND profile IS NULL")
            .bind(seal(key, s.organizer, PROFILE_FIELD, &address)?)
            .bind(s.id)
            .execute(db)
            .await?;
    }
    if newsletter {
        sqlx::query("UPDATE customers SET newsletter = TRUE WHERE id = ?")
            .bind(s.id)
            .execute(db)
            .await?;
    }
    Ok(())
}

/// The saved name and address, for filling in an order.
pub(crate) async fn profile(db: &MySqlPool, key: &DataKey, s: &Session) -> Result<Address> {
    let sealed: Option<Vec<u8>> = sqlx::query_scalar("SELECT profile FROM customers WHERE id = ?")
        .bind(s.id)
        .fetch_one(db)
        .await?;
    open(key, s.organizer, PROFILE_FIELD, sealed)
}

/// Removes the account. Orders and invoices stay as the law demands; the consent to news is withdrawn.
pub async fn delete(db: &MySqlPool, key: &DataKey, s: &Session) -> Result<()> {
    let lookup = key.lookup(s.organizer, &s.email);
    let mut tx = db.begin().await?;
    let companies: Vec<u64> = sqlx::query_scalar(
        "SELECT company_id FROM company_members WHERE customer_id = ? ORDER BY company_id FOR UPDATE",
    )
    .bind(s.id)
    .fetch_all(&mut *tx)
    .await?;
    for company in companies {
        hand_over(&mut tx, company, s.id).await?;
    }
    withdraw_consent(&mut tx, s.organizer, &lookup).await?;
    sqlx::query("DELETE FROM customer_logins WHERE organizer_id = ? AND email_lookup = ?")
        .bind(s.organizer)
        .bind(lookup.as_slice())
        .execute(&mut *tx)
        .await?;
    // Sessions, passkeys and memberships go with it.
    sqlx::query("DELETE FROM customers WHERE id = ?")
        .bind(s.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Takes one person out of a company that must stay usable for the others.
async fn hand_over(c: &mut MySqlConnection, company: u64, leaving: u64) -> Result<()> {
    let others: Vec<(u64, String)> = sqlx::query_as(
        "SELECT customer_id, role FROM company_members WHERE company_id = ? AND customer_id <> ? \
         AND role <> 'invited' ORDER BY customer_id",
    )
    .bind(company)
    .bind(leaving)
    .fetch_all(&mut *c)
    .await?;
    sqlx::query("DELETE FROM company_members WHERE company_id = ? AND customer_id = ?")
        .bind(company)
        .bind(leaving)
        .execute(&mut *c)
        .await?;
    match others.first() {
        None => remove_company(c, company).await,
        Some((next, _)) if others.iter().all(|(_, role)| role != "admin") => {
            sqlx::query(
                "UPDATE company_members SET role = 'admin' WHERE company_id = ? AND customer_id = ?",
            )
            .bind(company)
            .bind(next)
            .execute(c)
            .await?;
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

/// Without a member there is no company; its orders stay with the address that placed them.
async fn remove_company(c: &mut MySqlConnection, company: u64) -> Result<()> {
    sqlx::query("UPDATE orders SET company_id = NULL WHERE company_id = ?")
        .bind(company)
        .execute(&mut *c)
        .await?;
    let invited: Vec<u64> =
        sqlx::query_scalar("SELECT customer_id FROM company_members WHERE company_id = ?")
            .bind(company)
            .fetch_all(&mut *c)
            .await?;
    sqlx::query("DELETE FROM companies WHERE id = ?")
        .bind(company)
        .execute(&mut *c)
        .await?;
    for customer in invited {
        forget_unused(c, customer).await?;
    }
    Ok(())
}

// ---- Companies -----------------------------------------------------------------------------------------------

async fn companies(db: &MySqlPool, key: &DataKey, s: &Session) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT c.id, c.profile, m.role FROM company_members m JOIN companies c ON c.id = m.company_id \
         WHERE m.customer_id = ? ORDER BY c.id",
    )
    .bind(s.id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        let id: u64 = r.try_get(0)?;
        let address = open(key, s.organizer, COMPANY_FIELD, r.try_get(1)?)?;
        let role: String = r.try_get(2)?;
        let mut members = Vec::new();
        // Who else belongs to it is shown once the invitation is accepted.
        if role != "invited" {
            let list = sqlx::query(
                "SELECT c.id, c.email, c.profile, m.role FROM company_members m \
                 JOIN customers c ON c.id = m.customer_id WHERE m.company_id = ? ORDER BY c.id",
            )
            .bind(id)
            .fetch_all(db)
            .await?;
            for m in list {
                let member: u64 = m.try_get(0)?;
                let member_role: String = m.try_get(3)?;
                // A name typed by someone who only was invited is not shared before they accept.
                let name = match member_role.as_str() {
                    "invited" => String::new(),
                    _ => open(key, s.organizer, PROFILE_FIELD, m.try_get(2)?)?.name,
                };
                members.push(json!({
                    "id": member,
                    "email": key.decrypt(s.organizer, EMAIL_FIELD, &m.try_get::<Vec<u8>, _>(1)?)?,
                    "name": name,
                    "role": member_role,
                    "me": member == s.id,
                }));
            }
        }
        out.push(json!({
            "id": id, "me": s.id, "name": address.name, "street": address.street,
            "postal_code": address.postal_code, "city": address.city, "role": role, "members": members,
        }));
    }
    Ok(out)
}

/// The person's role; a company they are not part of does not exist for them.
async fn role(c: &mut MySqlConnection, s: &Session, company: u64) -> Result<String> {
    sqlx::query_scalar(
        "SELECT m.role FROM company_members m JOIN companies c ON c.id = m.company_id \
         WHERE m.company_id = ? AND m.customer_id = ? AND c.organizer_id = ?",
    )
    .bind(company)
    .bind(s.id)
    .bind(s.organizer)
    .fetch_optional(c)
    .await?
    .ok_or(Error::NotFound)
}

async fn require_admin(c: &mut MySqlConnection, s: &Session, company: u64) -> Result<()> {
    match role(c, s, company).await?.as_str() {
        "admin" => Ok(()),
        _ => Err(NOT_ADMIN),
    }
}

/// The billing address of a company the person may order for.
pub(crate) async fn billing(
    db: &MySqlPool,
    key: &DataKey,
    s: &Session,
    company: u64,
) -> Result<Address> {
    let mut c = db.acquire().await?;
    if role(&mut c, s, company).await? == "invited" {
        return Err(Error::NotFound);
    }
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT profile FROM companies WHERE id = ?")
        .bind(company)
        .fetch_one(&mut *c)
        .await?;
    open(key, s.organizer, COMPANY_FIELD, Some(sealed))
}

/// A company name goes into invitation mails, so it cannot carry a link.
fn company_address(new: &Address) -> Result<Address> {
    let address = new.clean(true)?;
    if address.name.contains("://") || address.name.contains("www.") {
        return Err(Error::Invalid("Der Firmenname darf keinen Link enthalten.").at("name"));
    }
    Ok(address)
}

pub async fn create_company(
    db: &MySqlPool,
    key: &DataKey,
    s: &Session,
    new: &Address,
) -> Result<u64> {
    let address = company_address(new)?;
    let mut tx = db.begin().await?;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM company_members WHERE customer_id = ?")
            .bind(s.id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= COMPANIES_PER_PERSON {
        return Err(Error::Invalid("Mehr Firmen sind nicht möglich."));
    }
    let id = sqlx::query(
        "INSERT INTO companies (organizer_id, profile, created_at) VALUES (?, ?, UTC_TIMESTAMP())",
    )
    .bind(s.organizer)
    .bind(seal(key, s.organizer, COMPANY_FIELD, &address)?)
    .execute(&mut *tx)
    .await?
    .last_insert_id();
    sqlx::query(
        "INSERT INTO company_members (company_id, customer_id, role) VALUES (?, ?, 'admin')",
    )
    .bind(id)
    .bind(s.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn update_company(
    db: &MySqlPool,
    key: &DataKey,
    s: &Session,
    company: u64,
    new: &Address,
) -> Result<()> {
    let mut c = db.acquire().await?;
    require_admin(&mut c, s, company).await?;
    let address = company_address(new)?;
    sqlx::query("UPDATE companies SET profile = ? WHERE id = ?")
        .bind(seal(key, s.organizer, COMPANY_FIELD, &address)?)
        .bind(company)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// The account of an address, created unproven if there is none yet.
pub(crate) async fn named(
    c: &mut MySqlConnection,
    key: &DataKey,
    organizer: u64,
    email: &str,
) -> Result<u64> {
    let lookup = key.lookup(organizer, email);
    sqlx::query(
        "INSERT INTO customers (organizer_id, email, email_lookup, created_at) \
         VALUES (?, ?, ?, UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE email_lookup = email_lookup",
    )
    .bind(organizer)
    .bind(key.encrypt(organizer, EMAIL_FIELD, email)?)
    .bind(lookup.as_slice())
    .execute(&mut *c)
    .await?;
    Ok(
        sqlx::query_scalar("SELECT id FROM customers WHERE organizer_id = ? AND email_lookup = ?")
            .bind(organizer)
            .bind(lookup.as_slice())
            .fetch_one(c)
            .await?,
    )
}

/// Forgets an address nobody has proven once nothing refers to it.
pub(crate) async fn forget_unused(c: &mut MySqlConnection, customer: u64) -> Result<()> {
    sqlx::query(
        "DELETE FROM customers WHERE id = ? AND verified_at IS NULL AND group_id IS NULL \
         AND NOT EXISTS (SELECT 1 FROM company_members m WHERE m.customer_id = customers.id)",
    )
    .bind(customer)
    .execute(c)
    .await?;
    Ok(())
}

pub async fn invite(
    db: &MySqlPool,
    config: &Config,
    ip: &str,
    s: &Session,
    company: u64,
    email: &str,
) -> Result<()> {
    let mut tx = db.begin().await?;
    require_admin(&mut tx, s, company).await?;
    let email = orders::mail_address(email).map_err(|e| e.at("email"))?;
    let from = organizer(db, config, s.organizer).await?;
    brake::attempt(db, ip, &format!("invite {}", s.id)).await?;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM company_members WHERE company_id = ?")
            .bind(company)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MEMBERS_PER_COMPANY {
        return Err(Error::Invalid("Mehr Personen sind nicht möglich."));
    }
    let key = &config.data_key;
    let member = named(&mut tx, key, s.organizer, email).await?;
    let added = sqlx::query(
        "INSERT IGNORE INTO company_members (company_id, customer_id, role) VALUES (?, ?, 'invited')",
    )
    .bind(company)
    .bind(member)
    .execute(&mut *tx)
    .await?;
    if added.rows_affected() == 0 {
        return Err(Error::Invalid("Diese Person ist schon dabei oder eingeladen.").at("email"));
    }
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT profile FROM companies WHERE id = ?")
        .bind(company)
        .fetch_one(&mut *tx)
        .await?;
    let name = open(key, s.organizer, COMPANY_FIELD, Some(sealed))?.name;
    let text = format!(
        "Guten Tag,\n\nSie sind zur Firma {name} bei {organizer} eingeladen. Als Mitglied sehen Sie die \
         Bestellungen der Firma und können für sie bestellen.\n\nZum Annehmen melden Sie sich mit dieser \
         E-Mail-Adresse an:\n{shop}account\n\nWenn Sie das nicht möchten, müssen Sie nichts tun.",
        organizer = from.name,
        shop = from.shop,
    );
    // Sent outside the transaction: a slow mail server must not hold rows.
    tx.commit().await?;
    let subject = format!("Einladung zur Firma {name}");
    if let Err(e) = send(config, &from, email, &subject, "Einladung", text).await {
        // Not kept if the person cannot learn of it.
        sqlx::query(
            "DELETE FROM company_members WHERE company_id = ? AND customer_id = ? AND role = 'invited'",
        )
        .bind(company)
        .bind(member)
        .execute(db)
        .await?;
        forget_unused(&mut *db.acquire().await?, member).await?;
        return Err(e);
    }
    Ok(())
}

pub async fn accept(db: &MySqlPool, s: &Session, company: u64) -> Result<()> {
    let mut c = db.acquire().await?;
    role(&mut c, s, company).await?;
    sqlx::query(
        "UPDATE company_members SET role = 'member' WHERE company_id = ? AND customer_id = ? AND role = 'invited'",
    )
    .bind(company)
    .bind(s.id)
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn admins(c: &mut MySqlConnection, company: u64) -> Result<Vec<u64>> {
    Ok(sqlx::query_scalar(
        "SELECT customer_id FROM company_members WHERE company_id = ? AND role = 'admin' FOR UPDATE",
    )
    .bind(company)
    .fetch_all(c)
    .await?)
}

/// Makes a member an administrator or the other way round.
pub async fn set_role(
    db: &MySqlPool,
    s: &Session,
    company: u64,
    member: u64,
    new: &str,
) -> Result<()> {
    if !matches!(new, "admin" | "member") {
        return Err(Error::Invalid("Diese Aufgabe gibt es nicht."));
    }
    let mut tx = db.begin().await?;
    require_admin(&mut tx, s, company).await?;
    if new == "member" && admins(&mut tx, company).await? == [member] {
        return Err(NEEDS_ADMIN);
    }
    let changed = sqlx::query(
        "UPDATE company_members SET role = ? WHERE company_id = ? AND customer_id = ? AND role <> 'invited'",
    )
    .bind(new)
    .bind(company)
    .bind(member)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// An administrator removes anyone; everyone removes themselves, which also declines an invitation.
pub async fn remove_member(db: &MySqlPool, s: &Session, company: u64, member: u64) -> Result<()> {
    let mut tx = db.begin().await?;
    let own = role(&mut tx, s, company).await?;
    if member != s.id && own != "admin" {
        return Err(NOT_ADMIN);
    }
    let found: Option<String> = sqlx::query_scalar(
        "SELECT role FROM company_members WHERE company_id = ? AND customer_id = ?",
    )
    .bind(company)
    .bind(member)
    .fetch_optional(&mut *tx)
    .await?;
    let removed = found.ok_or(Error::NotFound)?;
    let others: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM company_members WHERE company_id = ? AND customer_id <> ? AND role <> 'invited'",
    )
    .bind(company)
    .bind(member)
    .fetch_one(&mut *tx)
    .await?;
    if removed == "admin" && others > 0 && admins(&mut tx, company).await? == [member] {
        return Err(NEEDS_ADMIN);
    }
    sqlx::query("DELETE FROM company_members WHERE company_id = ? AND customer_id = ?")
        .bind(company)
        .bind(member)
        .execute(&mut *tx)
        .await?;
    if removed != "invited" && others == 0 {
        remove_company(&mut tx, company).await?;
    }
    forget_unused(&mut tx, member).await?;
    tx.commit().await?;
    Ok(())
}

// ---- Orders --------------------------------------------------------------------------------------------------

/// What an account may see: orders of its address, and those of its companies.
macro_rules! visible {
    () => {
        "o.organizer_id = ? AND ((o.company_id IS NULL AND o.email_lookup = ?) OR o.company_id IN \
         (SELECT company_id FROM company_members WHERE customer_id = ? AND role <> 'invited'))"
    };
}

pub async fn order_list(db: &MySqlPool, key: &DataKey, s: &Session) -> Result<Vec<Value>> {
    let lookup = key.lookup(s.organizer, &s.email);
    let rows = sqlx::query(concat!(
        "SELECT o.id, o.status, o.total_cents, DATE_FORMAT(o.reserved_until, '%Y-%m-%dT%TZ'), \
         DATE_FORMAT(o.created_at, '%Y-%m-%dT%TZ'), e.id, e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), \
         e.location, e.paper, e.punch, c.profile FROM orders o JOIN events e ON e.id = o.event_id \
         LEFT JOIN companies c ON c.id = o.company_id WHERE ",
        visible!(),
        " ORDER BY o.created_at DESC, o.id DESC"
    ))
    .bind(s.organizer)
    .bind(lookup.as_slice())
    .bind(s.id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        let id: u64 = r.try_get(0)?;
        let status: String = r.try_get(1)?;
        let total: u64 = r.try_get(2)?;
        let company = match r.try_get::<Option<Vec<u8>>, _>(11)? {
            Some(sealed) => Some(open(key, s.organizer, COMPANY_FIELD, Some(sealed))?.name),
            None => None,
        };
        let items: Vec<Value> = sqlx::query_as::<_, (String, u32, u64)>(
            "SELECT name, quantity, unit_price_cents FROM order_items WHERE order_id = ? ORDER BY id",
        )
        .bind(id)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|(name, quantity, price)| json!({"name": name, "quantity": quantity, "unit_price_cents": price}))
        .collect();
        let invoices = invoices::read(&mut *db.acquire().await?, key, s.organizer, id).await?;
        let original = invoices.iter().find(|i| i.kind == "invoice");
        let payment = match original {
            Some(invoice) if status == "reserved" => shop::payment(invoice, total),
            _ => Value::Null,
        };
        out.push(json!({
            "id": id,
            "status": status,
            "total_cents": total,
            "reserved_until": r.try_get::<String, _>(3)?,
            "created_at": r.try_get::<String, _>(4)?,
            "event": {
                "id": r.try_get::<u64, _>(5)?,
                "name": r.try_get::<String, _>(6)?,
                "starts_at": r.try_get::<String, _>(7)?,
                "location": r.try_get::<String, _>(8)?,
                "paper": r.try_get::<String, _>(9)?,
                "punch": r.try_get::<String, _>(10)?,
            },
            "company": company,
            "items": items,
            "invoice": original.map(|i| i.number.clone()),
            "cancellation": invoices.iter().find(|i| i.kind == "cancellation").map(|i| i.number.clone()),
            "payment": payment,
        }));
    }
    Ok(out)
}

/// A file of an order the account may see: (file name, PDF).
pub async fn order_file(
    db: &MySqlPool,
    key: &DataKey,
    s: &Session,
    order: u64,
    name: &str,
) -> Result<(String, Vec<u8>)> {
    let lookup = key.lookup(s.organizer, &s.email);
    let status: String = sqlx::query_scalar(concat!(
        "SELECT o.status FROM orders o WHERE o.id = ? AND ",
        visible!()
    ))
    .bind(order)
    .bind(s.organizer)
    .bind(lookup.as_slice())
    .bind(s.id)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    match name {
        "tickets" if status == "paid" => Ok((
            format!("Karten-{order}.pdf"),
            cards(db, key, s, order).await?,
        )),
        "invoice" | "cancellation" => {
            let invoice = invoices::read(&mut *db.acquire().await?, key, s.organizer, order)
                .await?
                .into_iter()
                .find(|i| i.kind == name)
                .ok_or(Error::NotFound)?;
            Ok((
                shop::invoice_file_name(&invoice),
                crate::einvoice::pdf(&invoice)?,
            ))
        }
        _ => Err(Error::NotFound),
    }
}

/// One card per place of a paid order.
async fn cards(db: &MySqlPool, key: &DataKey, s: &Session, order: u64) -> Result<Vec<u8>> {
    let r = sqlx::query(
        "SELECT o.buyer_name, e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), e.location, e.address, \
         e.paper, g.name FROM orders o JOIN events e ON e.id = o.event_id \
         JOIN organizers g ON g.id = o.organizer_id WHERE o.id = ?",
    )
    .bind(order)
    .fetch_one(db)
    .await?;
    let holder = key.decrypt(s.organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(0)?)?;
    let items: Vec<(String, u32)> =
        sqlx::query_as("SELECT name, quantity FROM order_items WHERE order_id = ? ORDER BY id")
            .bind(order)
            .fetch_all(db)
            .await?;
    let kinds = items
        .iter()
        .flat_map(|(name, quantity)| std::iter::repeat_n(name.as_str(), *quantity as usize));
    let starts_at: String = r.try_get(2)?;
    let location: String = r.try_get(3)?;
    let street: String = r.try_get(4)?;
    tickets::pdf(
        key,
        &tickets::Cards {
            order,
            organizer: &r.try_get::<String, _>(6)?,
            event: &r.try_get::<String, _>(1)?,
            when: &mails::date_time(&starts_at),
            place: &[location, street],
            paper: &r.try_get::<String, _>(5)?,
            holder: &holder,
        },
        &kinds.collect::<Vec<_>>(),
    )
}
