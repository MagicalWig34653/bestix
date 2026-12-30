//! OAuth 2.1 for assistants that cannot be given an access key: clients register themselves (RFC 7591), a
//! signed-in person agrees, the client redeems a code with PKCE (S256) and renews its tokens. Public clients
//! only. The tokens act with the rights of the person, on `/mcp` and nowhere else.

use crate::auth::{digest, secret};
use crate::error::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{MySqlPool, Row};
use url::Url;

const ACCESS_SECONDS: u32 = 3600;

/// RFC 9728: who hands out tokens for the MCP endpoint.
pub fn resource_metadata(public_url: &str) -> Value {
    json!({
        "resource": format!("{public_url}/mcp"),
        "authorization_servers": [public_url],
        "bearer_methods_supported": ["header"],
    })
}

/// RFC 8414.
pub fn server_metadata(public_url: &str) -> Value {
    json!({
        "issuer": public_url,
        "authorization_endpoint": format!("{public_url}/oauth/authorize"),
        "token_endpoint": format!("{public_url}/oauth/token"),
        "registration_endpoint": format!("{public_url}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "authorization_response_iss_parameter_supported": true,
    })
}

/// A protocol error as clients read it: a code from the RFCs, not a sentence.
#[derive(Debug)]
pub enum Failure {
    Protocol(&'static str),
    Service(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure::Service(e)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        Failure::Service(e.into())
    }
}

fn loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Where a code may be sent: https, or a program on the person's own computer.
fn redirect_allowed(uri: &str) -> bool {
    uri.len() <= 500
        && Url::parse(uri).is_ok_and(|u| {
            u.fragment().is_none()
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && (u.scheme() == "https" || (u.scheme() == "http" && loopback(&u)))
        })
}

/// Exactly a registered address; a program on the own computer picks its port anew each time (RFC 8252).
fn redirect_matches(registered: &str, asked: &str) -> bool {
    if registered == asked {
        return true;
    }
    let portless = |uri: &str| {
        let mut u = Url::parse(uri)
            .ok()
            .filter(|u| u.scheme() == "http" && loopback(u))?;
        u.set_port(None).ok()?;
        Some(u)
    };
    redirect_allowed(asked) && portless(registered).is_some_and(|r| portless(asked) == Some(r))
}

#[derive(Deserialize)]
pub struct Registration {
    #[serde(default)]
    client_name: String,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

pub async fn register(
    db: &MySqlPool,
    registration: Registration,
) -> std::result::Result<Value, Failure> {
    let uris = registration.redirect_uris;
    if uris.is_empty() || uris.len() > 5 || !uris.iter().all(|u| redirect_allowed(u)) {
        return Err(Failure::Protocol("invalid_redirect_uri"));
    }
    // The name comes from a stranger: no control or direction characters, and it has to fit the list.
    let name: String = registration
        .client_name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(64)
        .collect();
    let name = match name.trim() {
        "" => "Assistent",
        n => n,
    };
    // Registrations nobody agreed to are dropped after a day.
    sqlx::query(
        "DELETE FROM oauth_clients WHERE created_at < UTC_TIMESTAMP() - INTERVAL 1 DAY \
         AND id NOT IN (SELECT client_id FROM oauth_grants)",
    )
    .execute(db)
    .await?;
    let id = secret();
    sqlx::query(
        "INSERT INTO oauth_clients (id, name, redirect_uris, created_at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(&id)
    .bind(name)
    .bind(json!(uris).to_string())
    .execute(db)
    .await?;
    Ok(json!({
        "client_id": id,
        "client_name": name,
        "redirect_uris": uris,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    }))
}

/// The parameters of an authorization request, as the browser brings them.
#[derive(Deserialize, Serialize)]
pub struct AuthorizeRequest {
    #[serde(default)]
    response_type: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    resource: Option<String>,
}

/// A request whose client and return address are registered.
pub struct Checked {
    pub client_name: String,
    /// Why the client is sent back without a question, as an RFC 6749 code.
    pub refused: Option<&'static str>,
}

fn our_resource(public_url: &str, resource: Option<&str>) -> bool {
    resource.is_none_or(|r| {
        let r = r.trim_end_matches('/');
        r == public_url || r.strip_prefix(public_url) == Some("/mcp")
    })
}

/// Fails for an unknown client or address: then nothing may be sent anywhere.
pub async fn check(
    db: &MySqlPool,
    public_url: &str,
    request: &AuthorizeRequest,
) -> Result<Checked> {
    let unknown = Error::Invalid(
        "Diese Anfrage gehört zu keinem bekannten Assistenten. Bitte beginnen Sie die Verbindung im Assistenten neu.",
    );
    let row = sqlx::query("SELECT name, redirect_uris FROM oauth_clients WHERE id = ?")
        .bind(&request.client_id)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else { return Err(unknown) };
    let uris: Vec<String> = serde_json::from_str(&row.try_get::<String, _>(1)?).unwrap_or_default();
    if !uris
        .iter()
        .any(|u| redirect_matches(u, &request.redirect_uri))
    {
        return Err(unknown);
    }
    let refused = if request.response_type != "code" {
        Some("unsupported_response_type")
    } else if request.code_challenge_method != "S256"
        || request.code_challenge.len() != 43
        || !request
            .code_challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Some("invalid_request")
    } else if !our_resource(public_url, request.resource.as_deref()) {
        Some("invalid_target")
    } else {
        None
    };
    Ok(Checked {
        client_name: row.try_get(0)?,
        refused,
    })
}

/// The registered address with the answer; `iss` names who answers (RFC 9207).
pub fn back(public_url: &str, request: &AuthorizeRequest, answer: (&str, &str)) -> Result<String> {
    let mut url = Url::parse(&request.redirect_uri).map_err(|_| Error::NotFound)?;
    {
        let mut query = url.query_pairs_mut();
        query.append_pair(answer.0, answer.1);
        if let Some(state) = &request.state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", public_url);
    }
    Ok(url.into())
}

/// The person's answer; returns where the browser goes next.
pub async fn consent(
    db: &MySqlPool,
    public_url: &str,
    user_id: u64,
    request: &AuthorizeRequest,
    allow: bool,
) -> Result<String> {
    let checked = check(db, public_url, request).await?;
    if let Some(error) = checked.refused {
        return back(public_url, request, ("error", error));
    }
    if !allow {
        return back(public_url, request, ("error", "access_denied"));
    }
    sqlx::query("DELETE FROM oauth_codes WHERE expires_at < UTC_TIMESTAMP()")
        .execute(db)
        .await?;
    let code = secret();
    sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, challenge, expires_at) \
         VALUES (?, ?, ?, ?, ?, UTC_TIMESTAMP() + INTERVAL 5 MINUTE)",
    )
    .bind(digest(&code))
    .bind(&request.client_id)
    .bind(user_id)
    .bind(&request.redirect_uri)
    .bind(&request.code_challenge)
    .execute(db)
    .await?;
    back(public_url, request, ("code", &code))
}

#[derive(Deserialize)]
pub struct TokenRequest {
    #[serde(default)]
    grant_type: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_verifier: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    resource: Option<String>,
}

struct Pair {
    access: String,
    refresh: String,
}

impl Pair {
    fn new() -> Self {
        Self {
            access: format!("bxa_{}", secret()),
            refresh: format!("bxr_{}", secret()),
        }
    }

    fn answer(self) -> Value {
        json!({
            "access_token": self.access,
            "token_type": "Bearer",
            "expires_in": ACCESS_SECONDS,
            "refresh_token": self.refresh,
        })
    }
}

/// Connections that were not renewed in time disappear from the list.
pub async fn purge(db: &MySqlPool) -> Result<()> {
    sqlx::query(
        "DELETE t FROM api_tokens t JOIN oauth_grants g ON g.token_id = t.id \
         WHERE g.refresh_expires_at < UTC_TIMESTAMP()",
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn token(
    db: &MySqlPool,
    public_url: &str,
    request: TokenRequest,
) -> std::result::Result<Value, Failure> {
    if !our_resource(public_url, request.resource.as_deref()) {
        return Err(Failure::Protocol("invalid_target"));
    }
    purge(db).await?;
    match request.grant_type.as_str() {
        "authorization_code" => redeem(db, request).await,
        "refresh_token" => renew(db, request).await,
        _ => Err(Failure::Protocol("unsupported_grant_type")),
    }
}

const BAD_GRANT: Failure = Failure::Protocol("invalid_grant");

async fn redeem(db: &MySqlPool, request: TokenRequest) -> std::result::Result<Value, Failure> {
    let hash = digest(&request.code);
    let mut tx = db.begin().await?;
    let row = sqlx::query(
        "SELECT c.client_id, c.user_id, c.redirect_uri, c.challenge, k.name FROM oauth_codes c \
         JOIN oauth_clients k ON k.id = c.client_id JOIN users u ON u.id = c.user_id \
         WHERE c.code_hash = ? AND c.expires_at > UTC_TIMESTAMP() AND NOT u.disabled FOR UPDATE",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(BAD_GRANT)?;
    // Used up whatever happens next: a code is good for one try.
    sqlx::query("DELETE FROM oauth_codes WHERE code_hash = ?")
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(request.code_verifier.as_bytes()));
    let right = row.try_get::<String, _>(0)? == request.client_id
        && row.try_get::<String, _>(2)? == request.redirect_uri
        && (43..=128).contains(&request.code_verifier.len())
        && row.try_get::<String, _>(3)? == challenge;
    if !right {
        tx.commit().await?;
        return Err(BAD_GRANT);
    }
    let pair = Pair::new();
    let done = sqlx::query(
        "INSERT INTO api_tokens (user_id, name, token_hash, created_at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(row.try_get::<u64, _>(1)?)
    .bind(row.try_get::<String, _>(4)?)
    .bind(digest(&secret()))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO oauth_grants (token_id, client_id, access_hash, access_expires_at, refresh_hash, refresh_expires_at) \
         VALUES (?, ?, ?, UTC_TIMESTAMP() + INTERVAL ? SECOND, ?, UTC_TIMESTAMP() + INTERVAL 90 DAY)",
    )
    .bind(done.last_insert_id())
    .bind(&request.client_id)
    .bind(digest(&pair.access))
    .bind(ACCESS_SECONDS)
    .bind(digest(&pair.refresh))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(pair.answer())
}

async fn renew(db: &MySqlPool, request: TokenRequest) -> std::result::Result<Value, Failure> {
    let hash = digest(&request.refresh_token);
    let pair = Pair::new();
    let done = sqlx::query(
        "UPDATE oauth_grants g JOIN api_tokens t ON t.id = g.token_id JOIN users u ON u.id = t.user_id \
         SET g.previous_refresh_hash = g.refresh_hash, g.refresh_hash = ?, g.access_hash = ?, \
         g.access_expires_at = UTC_TIMESTAMP() + INTERVAL ? SECOND, \
         g.refresh_expires_at = UTC_TIMESTAMP() + INTERVAL 90 DAY \
         WHERE g.refresh_hash = ? AND g.client_id = ? AND NOT u.disabled",
    )
    .bind(digest(&pair.refresh))
    .bind(digest(&pair.access))
    .bind(ACCESS_SECONDS)
    .bind(&hash)
    .bind(&request.client_id)
    .execute(db)
    .await?;
    if done.rows_affected() > 0 {
        return Ok(pair.answer());
    }
    // A renewal token shown a second time was copied by someone: the whole connection ends.
    sqlx::query(
        "DELETE t FROM api_tokens t JOIN oauth_grants g ON g.token_id = t.id \
         WHERE g.previous_refresh_hash = ? AND g.client_id = ?",
    )
    .bind(&hash)
    .bind(&request.client_id)
    .execute(db)
    .await?;
    Err(BAD_GRANT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_only_go_over_https_or_to_the_own_computer() {
        for ok in [
            "https://client.example.test/cb?x=1",
            "http://localhost:8976/cb",
            "http://127.0.0.1/cb",
            "http://[::1]:3000/cb",
        ] {
            assert!(redirect_allowed(ok), "{ok}");
        }
        for bad in [
            "http://client.example.test/cb",
            "http://localhost.example.test/cb",
            "https://user@client.example.test/cb",
            "https://client.example.test/cb#part",
            "javascript:alert(1)",
            "/cb",
        ] {
            assert!(!redirect_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn only_a_program_on_the_own_computer_may_change_its_port() {
        assert!(redirect_matches(
            "http://127.0.0.1/cb",
            "http://127.0.0.1:5000/cb"
        ));
        assert!(!redirect_matches(
            "http://127.0.0.1/cb",
            "http://127.0.0.1:5000/other"
        ));
        assert!(!redirect_matches(
            "http://127.0.0.1/cb",
            "http://localhost:5000/cb"
        ));
        assert!(!redirect_matches(
            "https://client.example.test/cb",
            "https://client.example.test:8443/cb"
        ));
    }
}
