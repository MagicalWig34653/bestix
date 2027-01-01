//! Passkeys (WebAuthn) as a second way to sign in. The browser hands over the public key and the authenticator
//! data itself (`getPublicKey`, `getAuthenticatorData`), so only ES256 signatures have to be checked here.
//! Attestation is not asked for: a key is only ever added by its signed-in owner, with their password.
//! Challenges live in the database and work once, on any replica.

use crate::accounts::clean_name;
use crate::auth::{self, digest};
use crate::error::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, MySqlPool, Row};

const PRESENT: u8 = 0x01;
const VERIFIED: u8 = 0x04;
const WITH_CREDENTIAL: u8 = 0x40;
const MAX_PER_PERSON: i64 = 20;

/// Where passkeys are kept: staff and buyers are told apart by the tables, the checks are the same.
pub struct Realm {
    keys: &'static str,
    challenges: &'static str,
    owner: &'static str,
    /// Who may sign in: a condition on the owner `u`, with one value for `scope` where it has one.
    owners: &'static str,
}

pub const STAFF: Realm = Realm {
    keys: "passkeys",
    challenges: "passkey_challenges",
    owner: "user_id",
    owners: "users u ON u.id = p.user_id WHERE NOT u.disabled",
};

pub const BUYERS: Realm = Realm {
    keys: "customer_passkeys",
    challenges: "customer_passkey_challenges",
    owner: "customer_id",
    // An account belongs to one organizer.
    owners: "customers u ON u.id = p.customer_id WHERE u.organizer_id = ?",
};

/// What the device shows next to a new passkey.
pub struct Person<'a> {
    /// Unique across realms: a device replaces a passkey with the same handle.
    pub handle: &'a [u8],
    pub name: &'a str,
    pub display_name: &'a str,
}

fn sql(text: String) -> AssertSqlSafe<String> {
    // Only table and column names of the two realms above are put in.
    AssertSqlSafe(text)
}

/// Who the passkeys are for: the public address of this installation.
pub struct Site<'a> {
    pub origin: &'a str,
}

impl Site<'_> {
    /// Host name without port: what a passkey is bound to.
    fn id(&self) -> String {
        let origin = self.origin();
        let host = origin.split("//").nth(1).unwrap_or_default();
        match host.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or_default(),
            None => host.split(':').next().unwrap_or_default(),
        }
        .to_owned()
    }

    /// The origin as a browser spells it: scheme and host, without a path.
    fn origin(&self) -> String {
        let mut parts = self.origin.splitn(4, '/');
        let scheme = parts.next().unwrap_or_default();
        let host = parts.nth(1).unwrap_or_default();
        format!("{scheme}//{host}").to_lowercase()
    }
}

#[derive(Serialize)]
pub struct Passkey {
    pub id: u64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Deserialize)]
pub struct Registration {
    pub name: String,
    pub public_key: String,
    pub authenticator_data: String,
    pub client_data_json: String,
}

#[derive(Deserialize)]
pub struct Assertion {
    pub credential_id: String,
    pub authenticator_data: String,
    pub client_data_json: String,
    pub signature: String,
}

fn bytes(value: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(value).ok()
}

/// A new challenge: for adding a passkey to `user`, or (`None`) for a sign-in.
async fn challenge(db: &MySqlPool, realm: &Realm, user: Option<u64>) -> Result<String> {
    sqlx::query(sql(format!(
        "DELETE FROM {} WHERE expires_at < UTC_TIMESTAMP()",
        realm.challenges
    )))
    .execute(db)
    .await?;
    let challenge = auth::secret();
    sqlx::query(sql(format!(
        "INSERT INTO {} (challenge_hash, {}, expires_at) VALUES (?, ?, UTC_TIMESTAMP() + INTERVAL 5 MINUTE)",
        realm.challenges, realm.owner
    )))
    .bind(digest(&challenge))
    .bind(user)
    .execute(db)
    .await?;
    Ok(challenge)
}

/// Checks what the browser says it signed and uses up the challenge in it.
async fn client_data(
    db: &MySqlPool,
    realm: &Realm,
    site: &Site<'_>,
    json: &[u8],
    kind: &str,
    user: Option<u64>,
) -> Result<bool> {
    let data: Value = serde_json::from_slice(json).unwrap_or_default();
    if data["type"] != kind
        || data["origin"].as_str() != Some(&site.origin())
        || data["crossOrigin"] == true
    {
        return Ok(false);
    }
    let used = sqlx::query(sql(format!(
        "DELETE FROM {} WHERE challenge_hash = ? AND {} <=> ? AND expires_at > UTC_TIMESTAMP()",
        realm.challenges, realm.owner
    )))
    .bind(digest(data["challenge"].as_str().unwrap_or_default()))
    .bind(user)
    .execute(db)
    .await?;
    Ok(used.rows_affected() == 1)
}

/// (flags, counter) of authenticator data that is meant for this site and confirms a verified person.
fn authenticator_data(site: &Site<'_>, data: &[u8]) -> Option<(u8, u32)> {
    let flags = *data.get(32)?;
    let counter = u32::from_be_bytes(data.get(33..37)?.try_into().ok()?);
    let ours = data[..32] == Sha256::digest(site.id().as_bytes())[..];
    (ours && flags & PRESENT != 0 && flags & VERIFIED != 0).then_some((flags, counter))
}

pub async fn registration_options(
    db: &MySqlPool,
    realm: &Realm,
    site: &Site<'_>,
    user_id: u64,
    person: &Person<'_>,
    app_name: &str,
) -> Result<Value> {
    let exclude: Vec<String> = sqlx::query_scalar(sql(format!(
        "SELECT credential_id FROM {} WHERE {} = ?",
        realm.keys, realm.owner
    )))
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(json!({
        "challenge": challenge(db, realm, Some(user_id)).await?,
        "rp_id": site.id(),
        "rp_name": app_name,
        "user_id": URL_SAFE_NO_PAD.encode(person.handle),
        "user_name": person.name,
        "display_name": person.display_name,
        "exclude": exclude,
    }))
}

/// Stores the passkey. The challenge was only handed out after the person's password.
pub async fn register(
    db: &MySqlPool,
    realm: &Realm,
    site: &Site<'_>,
    user_id: u64,
    new: &Registration,
) -> Result<u64> {
    const REFUSED: Error =
        Error::Invalid("Der Passkey ließ sich nicht speichern. Bitte versuchen Sie es erneut.");
    let name = clean_name(&new.name, 100)?;
    let client = bytes(&new.client_data_json).ok_or(REFUSED)?;
    if !client_data(db, realm, site, &client, "webauthn.create", Some(user_id)).await? {
        return Err(REFUSED);
    }
    let data = bytes(&new.authenticator_data).ok_or(REFUSED)?;
    let (flags, counter) = authenticator_data(site, &data).ok_or(REFUSED)?;
    // After the fixed part: 16 bytes model id, 2 bytes length, then the credential id.
    let length = data
        .get(53..55)
        .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
        .ok_or(REFUSED)?;
    let credential = data.get(55..55 + length).ok_or(REFUSED)?;
    let public = bytes(&new.public_key).ok_or(REFUSED)?;
    if flags & WITH_CREDENTIAL == 0
        || !(1..=1023).contains(&length)
        || public.len() > 200
        || VerifyingKey::from_public_key_der(&public).is_err()
    {
        return Err(REFUSED);
    }
    let count: i64 = sqlx::query_scalar(sql(format!(
        "SELECT COUNT(*) FROM {} WHERE {} = ?",
        realm.keys, realm.owner
    )))
    .bind(user_id)
    .fetch_one(db)
    .await?;
    if count >= MAX_PER_PERSON {
        return Err(Error::Invalid(
            "Mehr Passkeys sind nicht möglich. Bitte entfernen Sie zuerst einen.",
        ));
    }
    let credential = URL_SAFE_NO_PAD.encode(credential);
    let done = sqlx::query(sql(format!(
        "INSERT INTO {} ({}, name, credential_hash, credential_id, public_key, sign_count, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, UTC_TIMESTAMP())",
        realm.keys, realm.owner
    )))
    .bind(user_id)
    .bind(name)
    .bind(digest(&credential))
    .bind(&credential)
    .bind(public)
    .bind(counter)
    .execute(db)
    .await;
    match done {
        Ok(done) => Ok(done.last_insert_id()),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            Err(Error::Invalid("Dieser Passkey ist schon gespeichert."))
        }
        Err(e) => Err(e.into()),
    }
}

/// Challenge for a sign-in. Nothing about any person is given away.
pub async fn login_options(db: &MySqlPool, realm: &Realm, site: &Site<'_>) -> Result<Value> {
    Ok(json!({"challenge": challenge(db, realm, None).await?, "rp_id": site.id()}))
}

/// The person the passkey belongs to, or `None` when anything does not fit.
pub async fn verify_login(
    db: &MySqlPool,
    realm: &Realm,
    site: &Site<'_>,
    scope: Option<u64>,
    a: &Assertion,
) -> Result<Option<u64>> {
    let (Some(client), Some(data), Some(signature)) = (
        bytes(&a.client_data_json),
        bytes(&a.authenticator_data),
        bytes(&a.signature),
    ) else {
        return Ok(None);
    };
    if !client_data(db, realm, site, &client, "webauthn.get", None).await? {
        return Ok(None);
    }
    let lookup = sql(format!(
        "SELECT p.id, p.{}, p.public_key, p.sign_count FROM {} p JOIN {} AND p.credential_hash = ?",
        realm.owner, realm.keys, realm.owners
    ));
    let mut query = sqlx::query(lookup);
    if let Some(scope) = scope {
        query = query.bind(scope);
    }
    let row = query
        .bind(digest(&a.credential_id))
        .fetch_optional(db)
        .await?;
    let (Some(row), Some((_, counter))) = (row, authenticator_data(site, &data)) else {
        return Ok(None);
    };
    let public: Vec<u8> = row.try_get(2)?;
    let stored: u32 = row.try_get(3)?;
    let mut signed = data.clone();
    signed.extend_from_slice(&Sha256::digest(&client));
    let good = VerifyingKey::from_public_key_der(&public)
        .ok()
        .zip(Signature::from_der(&signature).ok())
        .is_some_and(|(key, s)| key.verify(&signed, &s).is_ok());
    // A counter that does not grow hints at a copied key. Synced passkeys always say 0.
    if !good || (stored > 0 && counter <= stored) {
        return Ok(None);
    }
    sqlx::query(sql(format!(
        "UPDATE {} SET sign_count = ?, last_used_at = UTC_TIMESTAMP() WHERE id = ?",
        realm.keys
    )))
    .bind(counter)
    .bind(row.try_get::<u64, _>(0)?)
    .execute(db)
    .await?;
    Ok(Some(row.try_get(1)?))
}

pub async fn list(db: &MySqlPool, realm: &Realm, user_id: u64) -> Result<Vec<Passkey>> {
    let rows = sqlx::query(sql(format!(
        "SELECT id, name, DATE_FORMAT(created_at, '%Y-%m-%dT%TZ'), DATE_FORMAT(last_used_at, '%Y-%m-%dT%TZ') \
         FROM {} WHERE {} = ? ORDER BY id",
        realm.keys, realm.owner
    )))
    .bind(user_id)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(Passkey {
                id: r.try_get(0)?,
                name: r.try_get(1)?,
                created_at: r.try_get(2)?,
                last_used_at: r.try_get(3)?,
            })
        })
        .collect()
}

pub async fn remove(db: &MySqlPool, realm: &Realm, user_id: u64, id: u64) -> Result<()> {
    let done = sqlx::query(sql(format!(
        "DELETE FROM {} WHERE id = ? AND {} = ?",
        realm.keys, realm.owner
    )))
    .bind(id)
    .bind(user_id)
    .execute(db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_address_gives_origin_and_host() {
        for (url, origin, host) in [
            (
                "https://Tickets.example.test",
                "https://tickets.example.test",
                "tickets.example.test",
            ),
            (
                "http://localhost:8080",
                "http://localhost:8080",
                "localhost",
            ),
            (
                "https://example.test/shop",
                "https://example.test",
                "example.test",
            ),
        ] {
            let site = Site { origin: url };
            assert_eq!(site.origin(), origin);
            assert_eq!(site.id(), host);
        }
    }
}
