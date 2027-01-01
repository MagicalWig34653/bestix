//! HTTP: JSON API for the interface, the MCP endpoint and the embedded web interface.

use crate::accounts::{self, Actor, UserChange};
use crate::auth::{self, brake};
use crate::config::Config;
use crate::documents::{self, Design};
use crate::error::{Error, Result};
use crate::events::{self, EventInput};
use crate::passkeys::{self, Assertion, Registration, Site};
use crate::{
    invoices, layout, mails, mcp, oauth, orders, organizers, payments, reports, settings, shop,
};
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header, request::Parts};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post, put};
use axum::{Form, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::MySqlPool;
use std::net::SocketAddr;
use std::sync::Arc;

#[derive(rust_embed::RustEmbed)]
#[folder = "frontend/dist"]
#[allow_missing = true]
struct Assets;

pub struct App {
    pub db: MySqlPool,
    pub config: Config,
}

impl App {
    pub fn new(db: MySqlPool, config: Config) -> Arc<Self> {
        Arc::new(Self { db, config })
    }

    /// The one health check, behind `/ready` and the status report.
    async fn check_database(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.db).await?;
        Ok(())
    }

    /// The same health report for the interface and MCP; an error instead of a report if the check fails.
    pub async fn status(&self) -> Result<Value> {
        self.check_database().await?;
        Ok(json!({"version": crate::version()}))
    }
}

type Shared = State<Arc<App>>;
type Answer = Result<Json<Value>>;

const COOKIE: &str = "bestix_session";
/// A font file in base64 with room for the rest of the request.
const FONT_BODY: usize = documents::MAX_FONT_BYTES * 4 / 3 + 64 * 1024;

/// Room for a bank statement; everything else stays small.
const LARGE: usize = 3 * 1024 * 1024;

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut body = json!({"error": self.message()});
        if let Error::Field {
            field, organizer, ..
        } = self
        {
            body["field"] = json!(field);
            body["organizer"] = json!(organizer);
        }
        (status, Json(body)).into_response()
    }
}

/// A signed-in browser. Changing requests also need the CSRF token of the session.
struct Signed {
    actor: Actor,
    token: String,
    csrf: String,
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| {
            p.trim()
                .strip_prefix(COOKIE)?
                .strip_prefix('=')
                .map(str::to_string)
        })
}

impl FromRequestParts<Arc<App>> for Signed {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let token = cookie(&parts.headers).ok_or(Error::NotSignedIn)?;
        let (user_id, csrf) = auth::session(&app.db, &token).await?;
        if parts.method != Method::GET {
            let sent = parts
                .headers
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            if auth::digest(sent) != auth::digest(&csrf) {
                return Err(Error::Forbidden(
                    "Die Seite ist veraltet. Bitte laden Sie sie neu.",
                ));
            }
        }
        Ok(Signed {
            actor: accounts::actor(&app.db, user_id).await?,
            token,
            csrf,
        })
    }
}

async fn health() -> &'static str {
    "ok"
}

async fn ready(State(app): Shared) -> Response {
    match app.check_database().await {
        Ok(_) => "ok".into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

/// The host the request came in on, which decides whether it is a shop's own domain.
fn host(headers: &HeaderMap) -> &str {
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

async fn meta(State(app): Shared, headers: HeaderMap) -> Answer {
    Ok(Json(json!({
        "app_name": settings::app_name(&app.db).await?,
        "shop": shop::of_host(&app.db, host(&headers)).await?,
    })))
}

#[derive(Deserialize)]
struct ShopQuery {
    organizer: Option<u64>,
}

/// A shop's own domain shows only its organizer; the system address names one.
async fn shop_front(State(app): Shared, headers: HeaderMap, Query(q): Query<ShopQuery>) -> Answer {
    let own = shop::of_host(&app.db, host(&headers)).await?;
    let id = own.or(q.organizer).ok_or(Error::NotFound)?;
    let mut front = shop::front(&app.db, id).await?;
    front["own_domain"] = json!(own.is_some());
    Ok(Json(front))
}

async fn shop_event(State(app): Shared, headers: HeaderMap, Path(id): Path<u64>) -> Answer {
    let own = shop::of_host(&app.db, host(&headers)).await?;
    Ok(Json(shop::event(&app.db, id, own).await?))
}

async fn shop_challenge(State(app): Shared) -> Answer {
    Ok(Json(shop::challenge(&app.config.data_key)?))
}

async fn shop_order(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<shop::Purchase>,
) -> Result<Response> {
    let ip = client_ip(&app, peer, &headers);
    let own = shop::of_host(&app.db, host(&headers)).await?;
    let token = shop::order(&app.db, &app.config.data_key, &ip, own, body).await?;
    Ok((StatusCode::CREATED, Json(json!({"token": token}))).into_response())
}

async fn shop_confirmation(State(app): Shared, Path(token): Path<String>) -> Answer {
    Ok(Json(
        shop::confirmation(&app.db, &app.config.data_key, &token).await?,
    ))
}

async fn shop_invoice(State(app): Shared, Path(token): Path<String>) -> Result<Response> {
    let (name, pdf) = shop::invoice_pdf(&app.db, &app.config.data_key, &token).await?;
    Ok(download(&name, pdf))
}

async fn shop_settings(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    Ok(Json(
        shop::settings_view(&app.db, &s.actor, id, &app.config.public_url).await?,
    ))
}

async fn shop_check(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    Ok(Json(
        shop::check_domain(&app.db, &s.actor, id, &app.config.public_url).await?,
    ))
}

async fn documents_read(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    Ok(Json(documents::read(&app.db, &s.actor, id).await?))
}

async fn document_save(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
    Json(b): Json<Design>,
) -> Answer {
    documents::save(&app.db, &s.actor, id, &kind, &b).await?;
    ok()
}

async fn document_preview(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
    Json(b): Json<Design>,
) -> Answer {
    let pages = documents::preview(&app.db, &s.actor, id, &kind, &b).await?;
    Ok(Json(json!({"pages": pages})))
}

async fn document_pdf(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
    Json(b): Json<Design>,
) -> Result<Response> {
    let (name, pdf) = documents::preview_pdf(&app.db, &s.actor, id, &kind, &b).await?;
    Ok(download(&name, pdf))
}

#[derive(Deserialize)]
struct NewFont {
    name: String,
    /// The file in base64.
    data: String,
}

async fn font_add(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<NewFont>,
) -> Result<Response> {
    let font = documents::add_font(&app.db, &s.actor, id, &b.name, &b.data).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": font}))).into_response())
}

async fn font_file(
    State(app): Shared,
    s: Signed,
    Path((id, font)): Path<(u64, u64)>,
) -> Result<Response> {
    let data = documents::font_file(&app.db, &s.actor, id, font).await?;
    Ok(([(header::CONTENT_TYPE, "font/ttf")], data).into_response())
}

async fn font_remove(State(app): Shared, s: Signed, Path((id, font)): Path<(u64, u64)>) -> Answer {
    documents::remove_font(&app.db, &s.actor, id, font).await?;
    ok()
}

/// The built-in fonts, so the preview in the browser is set like the PDF.
async fn builtin_font(Path(style): Path<String>) -> Result<Response> {
    let data = match style.as_str() {
        "regular" => layout::REGULAR,
        "bold" => layout::BOLD,
        _ => return Err(Error::NotFound),
    };
    Ok(([(header::CONTENT_TYPE, "font/ttf")], data).into_response())
}

fn download(name: &str, pdf: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        pdf,
    )
        .into_response()
}

fn session_cookie(app: &App, value: &str, max_age: u32) -> (header::HeaderName, String) {
    let secure = if app.config.public_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    (
        header::SET_COOKIE,
        format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}"),
    )
}

async fn me_json(app: &App, actor: &Actor, csrf: &str) -> Result<Value> {
    let u = accounts::user(&app.db, actor.user_id).await?;
    Ok(json!({
        "id": u.id, "email": u.email, "name": u.name, "group_ids": u.group_ids,
        "rights": actor.rights, "csrf": csrf,
        "organizers": organizers::visible(&app.db, actor).await?,
        "mcp_url": format!("{}/mcp", app.config.public_url),
    }))
}

#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
}

fn client_ip(app: &App, peer: SocketAddr, headers: &HeaderMap) -> String {
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok());
    let forwarded: Vec<&str> = forwarded.collect();
    app.config
        .trusted_proxies
        .client_ip(peer.ip(), forwarded.into_iter())
        .to_string()
}

async fn login(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Login>,
) -> Result<Response> {
    let ip = client_ip(&app, peer, &headers);
    brake::attempt(&app.db, &ip, &body.email).await?;
    let user_id = match accounts::check_login(&app.db, &body.email, &body.password).await {
        Err(Error::Invalid(m)) => {
            return Ok((StatusCode::UNAUTHORIZED, Json(json!({"error": m}))).into_response());
        }
        other => other?,
    };
    brake::succeeded(&app.db, &ip, &body.email).await?;
    signed_in(&app, user_id).await
}

/// A fresh session and what the interface needs to know about the person.
async fn signed_in(app: &App, user_id: u64) -> Result<Response> {
    let (token, csrf) = auth::start_session(&app.db, user_id).await?;
    let me = me_json(app, &accounts::actor(&app.db, user_id).await?, &csrf).await?;
    Ok(([session_cookie(app, &token, 30 * 24 * 3600)], Json(me)).into_response())
}

fn site(app: &App) -> Site<'_> {
    Site {
        origin: &app.config.public_url,
    }
}

async fn passkey_login_challenge(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Answer {
    // Counts against the address like a password attempt, so nobody can fill the table.
    let ip = client_ip(&app, peer, &headers);
    brake::attempt(&app.db, &ip, "passkey").await?;
    let options = passkeys::login_options(&app.db, &site(&app)).await?;
    Ok(Json(options))
}

async fn passkey_login(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Assertion>,
) -> Result<Response> {
    let ip = client_ip(&app, peer, &headers);
    let Some(user_id) = passkeys::verify_login(&app.db, &site(&app), &body).await? else {
        let message = "Die Anmeldung mit diesem Passkey hat nicht geklappt.";
        return Ok((StatusCode::UNAUTHORIZED, Json(json!({"error": message}))).into_response());
    };
    brake::succeeded(&app.db, &ip, "passkey").await?;
    signed_in(&app, user_id).await
}

async fn passkey_list(State(app): Shared, s: Signed) -> Answer {
    Ok(Json(json!(passkeys::list(&app.db, s.actor.user_id).await?)))
}

#[derive(Deserialize)]
struct Confirm {
    password: String,
}

async fn passkey_register_challenge(
    State(app): Shared,
    s: Signed,
    Json(b): Json<Confirm>,
) -> Answer {
    accounts::check_password(&app.db, s.actor.user_id, &b.password).await?;
    let name = settings::app_name(&app.db).await?;
    let options =
        passkeys::registration_options(&app.db, &site(&app), s.actor.user_id, &name).await?;
    Ok(Json(options))
}

async fn passkey_add(
    State(app): Shared,
    s: Signed,
    Json(b): Json<Registration>,
) -> Result<Response> {
    let id = passkeys::register(&app.db, &site(&app), s.actor.user_id, &b).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))).into_response())
}

async fn passkey_remove(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    passkeys::remove(&app.db, s.actor.user_id, id).await?;
    ok()
}

async fn logout(State(app): Shared, s: Signed) -> Result<Response> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(auth::digest(&s.token))
        .execute(&app.db)
        .await?;
    Ok(([session_cookie(&app, "", 0)], Json(json!({"ok": true}))).into_response())
}

async fn me(State(app): Shared, s: Signed) -> Answer {
    Ok(Json(me_json(&app, &s.actor, &s.csrf).await?))
}

#[derive(Deserialize)]
struct LinkToken {
    token: String,
    #[serde(default)]
    password: String,
}

async fn link_check(State(app): Shared, Json(b): Json<LinkToken>) -> Answer {
    let (_, email) = accounts::link_owner(&app.db, &b.token).await?;
    Ok(Json(json!({"email": email})))
}

async fn link_use(State(app): Shared, Json(b): Json<LinkToken>) -> Answer {
    accounts::use_link(&app.db, &b.token, &b.password).await?;
    ok()
}

fn ok() -> Answer {
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn account_name(State(app): Shared, s: Signed, Json(b): Json<Name>) -> Answer {
    accounts::rename_self(&app.db, s.actor.user_id, &b.name).await?;
    ok()
}

#[derive(Deserialize)]
struct PasswordChange {
    current: String,
    password: String,
}

async fn account_password(State(app): Shared, s: Signed, Json(b): Json<PasswordChange>) -> Answer {
    accounts::change_password(&app.db, s.actor.user_id, &b.current, &b.password, &s.token).await?;
    ok()
}

async fn status(State(app): Shared, _: Signed) -> Answer {
    Ok(Json(app.status().await?))
}

async fn settings_read(State(app): Shared, s: Signed) -> Answer {
    s.actor.require(accounts::SETTINGS_MANAGE)?;
    Ok(Json(
        json!({"app_name": settings::app_name(&app.db).await?}),
    ))
}

/// What one save of the settings page changes; left out means unchanged.
#[derive(Deserialize)]
struct Settings {
    app_name: Option<String>,
    #[serde(default)]
    organizers: Vec<OrganizerChange>,
}

#[derive(Deserialize)]
struct OrganizerChange {
    id: u64,
    name: Option<String>,
    shop: Option<shop::Settings>,
}

/// All or nothing: the first rule that fails undoes what was written before it.
async fn settings_save(State(app): Shared, s: Signed, Json(b): Json<Settings>) -> Answer {
    s.actor.require(accounts::SETTINGS_MANAGE)?;
    let url = &app.config.public_url;
    let mut tx = app.db.begin().await?;
    if let Some(name) = &b.app_name {
        settings::set_app_name(&mut tx, &s.actor, name).await?;
    }
    for o in &b.organizers {
        if let Some(name) = &o.name {
            organizers::rename(&mut tx, &s.actor, o.id, name)
                .await
                .map_err(|e| e.of(o.id))?;
        }
        if let Some(new) = &o.shop {
            shop::save_settings(&mut tx, &s.actor, o.id, url, new)
                .await
                .map_err(|e| e.of(o.id))?;
        }
    }
    tx.commit().await?;
    ok()
}

async fn users(State(app): Shared, s: Signed) -> Answer {
    Ok(Json(json!(accounts::users(&app.db, &s.actor).await?)))
}

#[derive(Deserialize)]
struct NewUser {
    email: String,
    name: String,
    #[serde(default)]
    group_ids: Vec<u64>,
}

async fn user_create(State(app): Shared, s: Signed, Json(b): Json<NewUser>) -> Result<Response> {
    let url = &app.config.public_url;
    let (id, link) =
        accounts::create_user(&app.db, &s.actor, &b.email, &b.name, &b.group_ids, url).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "link": link}))).into_response())
}

#[derive(Deserialize)]
struct UserBody {
    email: String,
    name: String,
    disabled: bool,
    group_ids: Vec<u64>,
}

async fn user_update(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<UserBody>,
) -> Answer {
    let change = UserChange {
        email: &b.email,
        name: &b.name,
        disabled: b.disabled,
        group_ids: &b.group_ids,
    };
    accounts::update_user(&app.db, &s.actor, id, change).await?;
    ok()
}

async fn user_delete(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    accounts::delete_user(&app.db, &s.actor, id).await?;
    ok()
}

async fn user_link(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    let link = accounts::password_link(&app.db, &s.actor, id, &app.config.public_url).await?;
    Ok(Json(json!({"link": link})))
}

async fn groups(State(app): Shared, s: Signed) -> Answer {
    let groups = accounts::groups(&app.db, &s.actor).await?;
    Ok(Json(json!(groups)))
}

async fn rights(_: Signed) -> Json<Value> {
    Json(accounts::right_list())
}

#[derive(Deserialize)]
struct GroupBody {
    name: String,
    rights: Vec<String>,
    /// Only read when a group is created.
    #[serde(default)]
    organizer_id: Option<u64>,
}

async fn group_create(State(app): Shared, s: Signed, Json(b): Json<GroupBody>) -> Result<Response> {
    let id =
        accounts::save_group(&app.db, &s.actor, None, &b.name, &b.rights, b.organizer_id).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))).into_response())
}

async fn group_update(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<GroupBody>,
) -> Answer {
    accounts::save_group(&app.db, &s.actor, Some(id), &b.name, &b.rights, None).await?;
    ok()
}

async fn group_delete(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    accounts::delete_group(&app.db, &s.actor, id).await?;
    ok()
}

async fn organizer_list(State(app): Shared, s: Signed) -> Answer {
    Ok(Json(json!(organizers::visible(&app.db, &s.actor).await?)))
}

/// Every organizer by name, for choosing where a new group applies.
async fn organizer_names(State(app): Shared, s: Signed) -> Answer {
    let all: Vec<Value> = organizers::all(&app.db, &s.actor)
        .await?
        .into_iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    Ok(Json(json!(all)))
}

#[derive(Deserialize)]
struct OfOrganizer {
    organizer: u64,
}

async fn event_list(State(app): Shared, s: Signed, Query(q): Query<OfOrganizer>) -> Answer {
    Ok(Json(json!(
        events::list(&app.db, &s.actor, q.organizer).await?
    )))
}

#[derive(Deserialize)]
struct EventBody {
    /// Only read when an event is created.
    #[serde(default)]
    organizer_id: u64,
    #[serde(flatten)]
    event: EventInput,
}

async fn event_create(State(app): Shared, s: Signed, Json(b): Json<EventBody>) -> Result<Response> {
    let id = events::save(&app.db, &s.actor, b.organizer_id, None, &b.event).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))).into_response())
}

async fn event_read(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    Ok(Json(json!(events::get(&app.db, &s.actor, id).await?)))
}

async fn event_update(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<EventBody>,
) -> Answer {
    events::save(&app.db, &s.actor, b.organizer_id, Some(id), &b.event).await?;
    ok()
}

#[derive(Deserialize)]
struct PaidQuery {
    #[serde(default)]
    paid: bool,
}

async fn publish_warnings(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Query(q): Query<PaidQuery>,
) -> Answer {
    let warnings = shop::publish_warnings(&app.db, &s.actor, id, q.paid).await?;
    Ok(Json(json!({ "warnings": warnings })))
}

async fn event_publish(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    events::publish(&app.db, &s.actor, id).await?;
    ok()
}

async fn mail_list(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    let configured = app.config.mail.is_some();
    Ok(Json(mails::read(&app.db, &s.actor, id, configured).await?))
}

async fn mail_save(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
    Json(b): Json<mails::Wording>,
) -> Answer {
    mails::save(&app.db, &s.actor, id, &kind, &b).await?;
    ok()
}

async fn mail_reset(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
) -> Answer {
    mails::reset(&app.db, &s.actor, id, &kind).await?;
    ok()
}

async fn mail_preview(
    State(app): Shared,
    s: Signed,
    Path((id, kind)): Path<(u64, String)>,
    Json(b): Json<mails::Wording>,
) -> Answer {
    Ok(Json(
        mails::preview(&app.db, &s.actor, id, &kind, &b).await?,
    ))
}

async fn message_audience(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    let configured = app.config.mail.is_some();
    Ok(Json(
        mails::audience(&app.db, &s.actor, id, configured).await?,
    ))
}

#[derive(Deserialize)]
struct MessageBody {
    kind: String,
    message: String,
}

async fn message_send(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<MessageBody>,
) -> Answer {
    let recipients = mails::send_to_all(
        &app.db,
        &app.config.data_key,
        &s.actor,
        id,
        &b.kind,
        &b.message,
        app.config.mail.is_some(),
    )
    .await?;
    Ok(Json(json!({ "recipients": recipients })))
}

// ---- Reports -------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct ReportQuery {
    organizer: u64,
    event: Option<u64>,
    compare: Option<u64>,
}

async fn report(State(app): Shared, s: Signed, Query(q): Query<ReportQuery>) -> Answer {
    Ok(Json(
        reports::read(
            &app.db,
            &app.config,
            &s.actor,
            q.organizer,
            q.event,
            q.compare,
        )
        .await?,
    ))
}

#[derive(Deserialize)]
struct TilesBody {
    tiles: Vec<String>,
    #[serde(default)]
    wide: Vec<String>,
}

async fn tiles_save(State(app): Shared, s: Signed, Json(b): Json<TilesBody>) -> Answer {
    reports::save_tiles(&app.db, &s.actor, &b.tiles, &b.wide).await?;
    ok()
}

#[derive(Deserialize)]
struct WeeklyBody {
    organizer_id: u64,
    enabled: bool,
}

async fn weekly_save(State(app): Shared, s: Signed, Json(b): Json<WeeklyBody>) -> Answer {
    reports::set_weekly(&app.db, &s.actor, b.organizer_id, b.enabled).await?;
    ok()
}

async fn link_create(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<Name>,
) -> Result<Response> {
    let url = &app.config.public_url;
    let link = reports::create_link(&app.db, url, &s.actor, id, &b.name).await?;
    Ok((StatusCode::CREATED, Json(link)).into_response())
}

async fn link_rename(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<Name>,
) -> Answer {
    reports::rename_link(&app.db, &s.actor, id, &b.name).await?;
    ok()
}

async fn link_delete(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    reports::delete_link(&app.db, &s.actor, id).await?;
    ok()
}

// ---- Payments and invoices ---------------------------------------------------------------------------------

async fn payment_overview(State(app): Shared, s: Signed, Query(q): Query<OfOrganizer>) -> Answer {
    let key = &app.config.data_key;
    Ok(Json(json!(
        payments::overview(
            &app.db,
            key,
            &s.actor,
            q.organizer,
            app.config.mail.is_some()
        )
        .await?
    )))
}

async fn order_paid(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    orders::mark_paid(&app.db, &s.actor, id).await?;
    ok()
}

async fn order_unpaid(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::take_back(&app.db, &s.actor, id).await?;
    ok()
}

async fn order_cancel(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    orders::cancel(&app.db, &s.actor, id).await?;
    ok()
}

async fn order_refunded(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::refunded(&app.db, &s.actor, id).await?;
    ok()
}

async fn order_reminder(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    let key = &app.config.data_key;
    Ok(Json(json!(
        payments::reminder(&app.db, key, &s.actor, id).await?
    )))
}

async fn order_reminded(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::reminded(&app.db, &s.actor, id).await?;
    ok()
}

#[derive(Deserialize)]
struct StatementBody {
    organizer_id: u64,
    content_base64: String,
}

async fn statement_import(State(app): Shared, s: Signed, Json(b): Json<StatementBody>) -> Answer {
    use base64::Engine;
    let file = base64::engine::general_purpose::STANDARD
        .decode(&b.content_base64)
        .map_err(|_| {
            Error::Invalid("Die Datei ist nicht angekommen. Bitte wählen Sie sie noch einmal.")
        })?;
    let key = &app.config.data_key;
    Ok(Json(json!(
        payments::import(&app.db, key, &s.actor, b.organizer_id, &file).await?
    )))
}

async fn transaction_assign(
    State(app): Shared,
    s: Signed,
    Path(id): Path<u64>,
    Json(b): Json<payments::Target>,
) -> Answer {
    payments::assign(&app.db, &app.config.data_key, &s.actor, id, &b).await?;
    ok()
}

async fn transaction_unassign(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::unassign(&app.db, &s.actor, id).await?;
    ok()
}

async fn transaction_dismiss(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::set_aside(&app.db, &s.actor, id, true).await?;
    ok()
}

async fn transaction_restore(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    payments::set_aside(&app.db, &s.actor, id, false).await?;
    ok()
}

fn file(kind: &'static str, name: &str, content: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        content,
    )
        .into_response()
}

async fn invoice_list(State(app): Shared, s: Signed, Query(q): Query<OfOrganizer>) -> Answer {
    let key = &app.config.data_key;
    Ok(Json(json!(
        invoices::list(&app.db, key, &s.actor, q.organizer).await?
    )))
}

async fn invoice_download(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Result<Response> {
    let (name, pdf) = invoices::download(&app.db, &app.config.data_key, &s.actor, id).await?;
    Ok(file("application/pdf", &name, pdf))
}

async fn invoice_csv(
    State(app): Shared,
    s: Signed,
    Query(q): Query<OfOrganizer>,
) -> Result<Response> {
    let csv = invoices::export_csv(&app.db, &app.config.data_key, &s.actor, q.organizer).await?;
    Ok(file(
        "text/csv; charset=utf-8",
        "Rechnungen.csv",
        csv.into_bytes(),
    ))
}

async fn invoice_list_pdf(
    State(app): Shared,
    s: Signed,
    Query(q): Query<OfOrganizer>,
) -> Result<Response> {
    let pdf = invoices::export_pdf(&app.db, &app.config.data_key, &s.actor, q.organizer).await?;
    Ok(file("application/pdf", "Rechnungen.pdf", pdf))
}

async fn tokens(State(app): Shared, s: Signed) -> Answer {
    Ok(Json(json!(
        accounts::tokens(&app.db, s.actor.user_id).await?
    )))
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
    #[serde(default)]
    password: String,
}

async fn token_create(State(app): Shared, s: Signed, Json(b): Json<NewToken>) -> Result<Response> {
    let (id, token) =
        accounts::create_token(&app.db, s.actor.user_id, &b.name, &b.password).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "token": token}))).into_response())
}

async fn token_revoke(State(app): Shared, s: Signed, Path(id): Path<u64>) -> Answer {
    accounts::revoke_token(&app.db, s.actor.user_id, id).await?;
    ok()
}

async fn assistant(
    State(app): Shared,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> Result<Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let user_id = match token {
        Some(token) => auth::token_user(&app.db, token.trim()).await,
        None => Err(Error::NotSignedIn),
    };
    let user_id = match user_id {
        // Tells a client without a key where to start with OAuth (RFC 9728).
        Err(Error::NotSignedIn) => {
            let mut hint = format!(
                "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"",
                app.config.public_url
            );
            if token.is_some() {
                hint.push_str(", error=\"invalid_token\"");
            }
            return Ok(([(header::WWW_AUTHENTICATE, hint)], Error::NotSignedIn).into_response());
        }
        other => other?,
    };
    let actor = accounts::actor(&app.db, user_id).await?;
    Ok(match mcp::handle(&app, &actor, &message).await {
        Some(answer) => Json(answer).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    })
}

async fn resource_metadata(State(app): Shared) -> Json<Value> {
    Json(oauth::resource_metadata(&app.config.public_url))
}

async fn server_metadata(State(app): Shared) -> Json<Value> {
    Json(oauth::server_metadata(&app.config.public_url))
}

impl IntoResponse for oauth::Failure {
    fn into_response(self) -> Response {
        match self {
            oauth::Failure::Protocol(code) => {
                (StatusCode::BAD_REQUEST, Json(json!({"error": code}))).into_response()
            }
            oauth::Failure::Service(e) => e.into_response(),
        }
    }
}

async fn oauth_register(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<oauth::Registration>,
) -> std::result::Result<Response, oauth::Failure> {
    // Nobody is signed in here, so it counts against the address like a password attempt.
    brake::attempt(&app.db, &client_ip(&app, peer, &headers), "oauth-register").await?;
    let client = oauth::register(&app.db, body).await?;
    Ok((StatusCode::CREATED, Json(client)).into_response())
}

/// Where the browser arrives from the assistant: on to the consent page of the interface, or back with an error.
async fn oauth_authorize(
    State(app): Shared,
    uri: Uri,
    Query(request): Query<oauth::AuthorizeRequest>,
) -> Result<Redirect> {
    let public = &app.config.public_url;
    let page = format!("{public}/#/authorize?{}", uri.query().unwrap_or_default());
    match oauth::check(&app.db, public, &request).await {
        Ok(oauth::Checked {
            refused: Some(error),
            ..
        }) => Ok(Redirect::to(&oauth::back(
            public,
            &request,
            ("error", error),
        )?)),
        // An unknown client is explained on the page; nothing is sent to its address.
        Ok(_) | Err(Error::Invalid(_)) => Ok(Redirect::to(&page)),
        Err(e) => Err(e),
    }
}

async fn oauth_token(
    State(app): Shared,
    Form(body): Form<oauth::TokenRequest>,
) -> std::result::Result<Json<Value>, oauth::Failure> {
    Ok(Json(
        oauth::token(&app.db, &app.config.public_url, body).await?,
    ))
}

async fn oauth_request(
    State(app): Shared,
    _: Signed,
    Query(request): Query<oauth::AuthorizeRequest>,
) -> Answer {
    // Nothing to try again for an unknown client: the page tells "not there" from a failed load.
    let checked = match oauth::check(&app.db, &app.config.public_url, &request).await {
        Err(Error::Invalid(_)) => Err(Error::NotFound),
        other => other,
    }?;
    let back = oauth::back(&app.config.public_url, &request, ("error", "access_denied"))?;
    let host = url::Url::parse(&back)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string));
    Ok(Json(
        json!({"client_name": checked.client_name, "host": host}),
    ))
}

#[derive(Deserialize)]
struct Consent {
    request: oauth::AuthorizeRequest,
    allow: bool,
}

async fn oauth_consent(State(app): Shared, s: Signed, Json(b): Json<Consent>) -> Answer {
    let redirect = oauth::consent(
        &app.db,
        &app.config.public_url,
        s.actor.user_id,
        &b.request,
        b.allow,
    )
    .await?;
    Ok(Json(json!({ "redirect": redirect })))
}

/// Embedded interface. Routes live in the fragment, so only files are looked up here.
async fn asset(uri: Uri) -> Response {
    let path = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        p => p,
    };
    let Some(file) = Assets::get(path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let kind = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, kind.as_ref()),
            (header::CACHE_CONTROL, cache),
        ],
        Body::from(file.data),
    )
        .into_response()
}

async fn security_headers(request: Request, next: Next) -> Response {
    let api = !request.uri().path().starts_with("/assets/");
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    for (name, value) in [
        (
            "content-security-policy",
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
             frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
        ),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    if api && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route(
            "/mcp",
            post(assistant).layer(DefaultBodyLimit::max(FONT_BODY.max(LARGE))),
        )
        .route(
            "/.well-known/oauth-protected-resource",
            get(resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(server_metadata),
        )
        .route("/oauth/register", post(oauth_register))
        .route("/oauth/authorize", get(oauth_authorize))
        .route("/oauth/token", post(oauth_token))
        .route("/api/oauth/request", get(oauth_request))
        .route("/api/oauth/consent", post(oauth_consent))
        .route("/api/meta", get(meta))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route(
            "/api/login/passkey/challenge",
            post(passkey_login_challenge),
        )
        .route("/api/login/passkey", post(passkey_login))
        .route("/api/account/passkeys", get(passkey_list).post(passkey_add))
        .route(
            "/api/account/passkeys/challenge",
            post(passkey_register_challenge),
        )
        .route("/api/account/passkeys/{id}", delete(passkey_remove))
        .route("/api/me", get(me))
        .route("/api/password-link/check", post(link_check))
        .route("/api/password-link/use", post(link_use))
        .route("/api/account/name", put(account_name))
        .route("/api/account/password", put(account_password))
        .route("/api/status", get(status))
        .route("/api/settings", get(settings_read).put(settings_save))
        .route("/api/rights", get(rights))
        .route("/api/organizers", get(organizer_list))
        .route("/api/organizers/all", get(organizer_names))
        .route("/api/organizers/{id}/shop", get(shop_settings))
        .route("/api/organizers/{id}/mails", get(mail_list))
        .route(
            "/api/organizers/{id}/mails/{kind}",
            put(mail_save).delete(mail_reset),
        )
        .route(
            "/api/organizers/{id}/mails/{kind}/preview",
            post(mail_preview),
        )
        .route(
            "/api/events/{id}/mails",
            get(message_audience).post(message_send),
        )
        .route("/api/organizers/{id}/shop/check", post(shop_check))
        .route(
            "/api/organizers/{id}/publish-warnings",
            get(publish_warnings),
        )
        .route("/api/shop", get(shop_front))
        .route("/api/shop/events/{id}", get(shop_event))
        .route("/api/shop/challenge", get(shop_challenge))
        .route("/api/shop/orders", post(shop_order))
        .route("/api/shop/orders/{token}", get(shop_confirmation))
        .route("/api/shop/orders/{token}/invoice", get(shop_invoice))
        .route("/api/organizers/{id}/documents", get(documents_read))
        .route("/api/organizers/{id}/documents/{kind}", put(document_save))
        .route(
            "/api/organizers/{id}/documents/{kind}/preview",
            post(document_preview),
        )
        .route(
            "/api/organizers/{id}/documents/{kind}/pdf",
            post(document_pdf),
        )
        .route(
            "/api/organizers/{id}/fonts",
            post(font_add).layer(DefaultBodyLimit::max(FONT_BODY)),
        )
        .route(
            "/api/organizers/{id}/fonts/{font}",
            get(font_file).delete(font_remove),
        )
        .route("/api/fonts/{style}", get(builtin_font))
        .route("/api/events", get(event_list).post(event_create))
        .route("/api/events/{id}", get(event_read).put(event_update))
        .route("/api/events/{id}/publish", post(event_publish))
        .route("/api/reports", get(report))
        .route("/api/reports/tiles", put(tiles_save))
        .route("/api/reports/weekly", put(weekly_save))
        .route("/api/events/{id}/links", post(link_create))
        .route("/api/links/{id}", put(link_rename).delete(link_delete))
        .route("/api/payments", get(payment_overview))
        .route("/api/orders/{id}/paid", post(order_paid))
        .route("/api/orders/{id}/unpaid", post(order_unpaid))
        .route("/api/orders/{id}/cancel", post(order_cancel))
        .route("/api/orders/{id}/refunded", post(order_refunded))
        .route("/api/orders/{id}/reminder", get(order_reminder))
        .route("/api/orders/{id}/reminded", post(order_reminded))
        .route(
            "/api/statements",
            post(statement_import).layer(DefaultBodyLimit::max(LARGE)),
        )
        .route("/api/transactions/{id}/assign", post(transaction_assign))
        .route(
            "/api/transactions/{id}/unassign",
            post(transaction_unassign),
        )
        .route("/api/transactions/{id}/dismiss", post(transaction_dismiss))
        .route("/api/transactions/{id}/restore", post(transaction_restore))
        .route("/api/invoices", get(invoice_list))
        .route("/api/invoices/{id}/pdf", get(invoice_download))
        .route("/api/invoices/export.csv", get(invoice_csv))
        .route("/api/invoices/export.pdf", get(invoice_list_pdf))
        .route("/api/users", get(users).post(user_create))
        .route("/api/users/{id}", put(user_update).delete(user_delete))
        .route("/api/users/{id}/password-link", post(user_link))
        .route("/api/groups", get(groups).post(group_create))
        .route("/api/groups/{id}", put(group_update).delete(group_delete))
        .route("/api/tokens", get(tokens).post(token_create))
        .route("/api/tokens/{id}", delete(token_revoke))
        .fallback(get(asset))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(security_headers))
        .with_state(app)
}
