//! MCP over HTTP (JSON-RPC, stateless) with a personal access token. Every tool calls the same function as the
//! web interface, with the rights of the token's owner. To add a tool: one entry in `TOOLS`, one arm in `call`.
//! Protocol handling follows newsletter-rs (MIT, see NOTICE).

use crate::accounts::{
    self, Actor, CUSTOMERS_MANAGE, DESIGN_MANAGE, EVENTS_MANAGE, EVENTS_VIEW, ORDERS_VIEW,
    PAYMENTS_MANAGE, SETTINGS_MANAGE, USERS_MANAGE, UserChange,
};
use crate::documents::{self, Design};
use crate::error::{Error, Result};
use crate::events::{self, EventInput};
use crate::layout::Item;
use crate::web::App;
use crate::{
    customer_groups, invoices, mails, orders, organizers, payments, reports, settings, shop,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

struct Tool {
    name: &'static str,
    /// Right needed to see and call it.
    right: Option<&'static str>,
    description: &'static str,
    /// JSON schema properties and the required ones.
    params: &'static str,
    required: &'static [&'static str],
}

const ID: &str = r#"{"id":{"type":"integer"}}"#;
const CONFIRM: &str = r#"{"id":{"type":"integer"},"confirm":{"type":"boolean","description":"true only after the person agreed"}}"#;

const TOOLS: &[Tool] = &[
    Tool {
        name: "service_status",
        right: None,
        description: "Health of the service: its version; an error if the database does not answer.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "account_read",
        right: None,
        description: "Who this token acts for, with rights.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "account_rename",
        right: None,
        description: "Change the own display name.",
        params: r#"{"name":{"type":"string"}}"#,
        required: &["name"],
    },
    Tool {
        name: "tokens_list",
        right: None,
        description: "Own assistant access: keys and connected assistants (connection: true), without secrets.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "token_revoke",
        right: None,
        description: "Revoke an own access token. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "organizers_list",
        right: None,
        description: "Organizers this person works for, with rights.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "organizer_rename",
        right: Some(SETTINGS_MANAGE),
        description: "Change the name of an organizer.",
        params: r#"{"id":{"type":"integer"},"name":{"type":"string"}}"#,
        required: &["id", "name"],
    },
    Tool {
        name: "organizer_shop_read",
        right: Some(SETTINGS_MANAGE),
        description: "Shop of an organizer: own domain, legal links, invoice data, shop address.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "organizer_shop_save",
        right: Some(SETTINGS_MANAGE),
        description: "Change shop domain (host name, empty for none), imprint and privacy links, and what invoices state. Omitted fields stay.",
        params: r#"{"id":{"type":"integer"},"shop_domain":{"type":"string"},"imprint_url":{"type":"string"},"privacy_url":{"type":"string"},"address":{"type":"string"},"postal_code":{"type":"string"},"city":{"type":"string"},"tax_number":{"type":"string"},"iban":{"type":"string"},"bic":{"type":"string"},"contact_name":{"type":"string"},"contact_phone":{"type":"string"},"contact_email":{"type":"string"}}"#,
        required: &["id"],
    },
    Tool {
        name: "organizer_domain_check",
        right: Some(SETTINGS_MANAGE),
        description: "Check DNS, certificate and reachability of the organizer's shop domain.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "documents_read",
        right: Some(DESIGN_MANAGE),
        description: "Designs of invoice, ticket and certificate of an organizer, its own fonts and, per document, the placeholders such as {name} its texts may use.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "document_save",
        right: Some(DESIGN_MANAGE),
        description: "Change the design of one document; omitted fields stay. format: a4_fold (A4 to fold) or a6 for tickets, a4 otherwise. font_id 0 is the built-in font. color is #rrggbb. title heads ticket and certificate. payment_code prints the code for banking apps on invoices.",
        params: r#"{"organizer_id":{"type":"integer"},"kind":{"type":"string","enum":["invoice","ticket","certificate"]},"format":{"type":"string","enum":["a4","a4_fold","a6"]},"font_id":{"type":"integer"},"color":{"type":"string"},"title":{"type":"string"},"text":{"type":"string"},"footer":{"type":"string"},"payment_code":{"type":"boolean"}}"#,
        required: &["organizer_id", "kind"],
    },
    Tool {
        name: "document_preview",
        right: Some(DESIGN_MANAGE),
        description: "The words a saved design prints, with sample values.",
        params: r#"{"organizer_id":{"type":"integer"},"kind":{"type":"string","enum":["invoice","ticket","certificate"]}}"#,
        required: &["organizer_id", "kind"],
    },
    Tool {
        name: "font_add",
        right: Some(DESIGN_MANAGE),
        description: "Add an own font (TTF or OTF, at most 2 MB, data in base64). Only fonts the organizer may embed in documents.",
        params: r#"{"organizer_id":{"type":"integer"},"name":{"type":"string"},"data":{"type":"string"}}"#,
        required: &["organizer_id", "name", "data"],
    },
    Tool {
        name: "font_remove",
        right: Some(DESIGN_MANAGE),
        description: "Remove an own font that no design uses. Ask the person first.",
        params: r#"{"organizer_id":{"type":"integer"},"id":{"type":"integer"},"confirm":{"type":"boolean","description":"true only after the person agreed"}}"#,
        required: &["organizer_id", "id", "confirm"],
    },
    Tool {
        name: "events_list",
        right: Some(EVENTS_VIEW),
        description: "Events of an organizer with status, sold places and capacity: coming ones first, then past ones (past: true).",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "event_read",
        right: Some(EVENTS_VIEW),
        description: "One event with its ticket types and shop_link. Prices are in cents.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "event_save",
        right: Some(EVENTS_MANAGE),
        description: "Create a draft event (organizer_id) or change a draft (id). starts_at is local time YYYY-MM-DDTHH:MM, price_cents includes tax, capacity may be left out for unlimited, max_per_order is the most tickets in one order (default 10). Optional texts for the event page: summary (one sentence, 200), description (2000, line breaks allowed), ends_at (like starts_at), address (street of the venue) and per ticket type a description (200). Leaving an optional text out on a change clears it. secret: true keeps the event off the shop's start page; only its shop_link (see event_read) leads there; left out on a change it stays as it is. Per ticket type early_price_cents and early_until (YYYY-MM-DD) give a lower price up to and including that day. add_on: true makes a ticket type an extra (an added talk, a meal) sold only once per normal ticket, bought with it or later. paper (mint, yellow, rose, blue) and punch (star, moon, leaf, heart, drop, bolt) are the look of the event's tickets; left out, a new event takes the next ones and a change keeps them.",
        params: r#"{"id":{"type":"integer"},"organizer_id":{"type":"integer"},"name":{"type":"string"},"starts_at":{"type":"string"},"location":{"type":"string"},"max_per_order":{"type":"integer"},"summary":{"type":"string"},"description":{"type":"string"},"ends_at":{"type":"string"},"address":{"type":"string"},"secret":{"type":"boolean"},"paper":{"type":"string","enum":["mint","yellow","rose","blue"]},"punch":{"type":"string","enum":["star","moon","leaf","heart","drop","bolt"]},"ticket_types":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"price_cents":{"type":"integer"},"capacity":{"type":"integer"},"description":{"type":"string"},"early_price_cents":{"type":"integer"},"early_until":{"type":"string"},"add_on":{"type":"boolean"}},"required":["name","price_cents"]}}}"#,
        required: &["name", "starts_at", "location", "ticket_types"],
    },
    Tool {
        name: "event_publish",
        right: Some(EVENTS_MANAGE),
        description: "Publish a draft, which puts it on sale. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "report_read",
        right: Some(EVENTS_VIEW),
        description: "Figures of an organizer's events: sold places, days left, the sales curve by days before the event, the comparison with earlier events, money (if allowed), campaign links, the own tiles and weekly report. Without event_id the next event; compare_id 0 for no comparison. Amounts in cents.",
        params: r#"{"organizer_id":{"type":"integer"},"event_id":{"type":"integer"},"compare_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "report_tiles_save",
        right: Some(EVENTS_VIEW),
        description: "Choose the own tiles of the overview and the reports: tiles in the order shown, wide those that take two places.",
        params: r#"{"tiles":{"type":"array","items":{"type":"string","enum":["sold","remaining","comparison","free","open","paid"]}},"wide":{"type":"array","items":{"type":"string","enum":["sold","remaining","comparison","free","open","paid"]}}}"#,
        required: &["tiles"],
    },
    Tool {
        name: "report_weekly_set",
        right: Some(EVENTS_VIEW),
        description: "Switch the own weekly report by mail for one organizer on or off (off by default, sent on Mondays).",
        params: r#"{"organizer_id":{"type":"integer"},"enabled":{"type":"boolean"}}"#,
        required: &["organizer_id", "enabled"],
    },
    Tool {
        name: "campaign_link_create",
        right: Some(EVENTS_MANAGE),
        description: "A link to a published event that counts the tickets ordered through it, without cookies.",
        params: r#"{"event_id":{"type":"integer"},"name":{"type":"string"}}"#,
        required: &["event_id", "name"],
    },
    Tool {
        name: "campaign_link_rename",
        right: Some(EVENTS_MANAGE),
        description: "Give a campaign link another name; address and count stay.",
        params: r#"{"id":{"type":"integer"},"name":{"type":"string"}}"#,
        required: &["id", "name"],
    },
    Tool {
        name: "campaign_link_delete",
        right: Some(EVENTS_MANAGE),
        description: "Remove a campaign link and its count; the orders stay. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "mails_read",
        right: Some(EVENTS_MANAGE),
        description: "The mails of an organizer: when each is sent, subject, text, placeholders, and whether a mail server is set up.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "payments_read",
        right: Some(ORDERS_VIEW),
        description: "Payments of an organizer: open orders, paid ones, refunds due, and incoming bookings to check (review) or set aside (dismissed). Amounts in cents.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "mail_save",
        right: Some(EVENTS_MANAGE),
        description: "Change subject or text of one mail (kind as in mails_read). Omitted parts stay. Placeholders are written in braces.",
        params: r#"{"organizer_id":{"type":"integer"},"kind":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}}"#,
        required: &["organizer_id", "kind"],
    },
    Tool {
        name: "mail_reset",
        right: Some(EVENTS_MANAGE),
        description: "Go back to the program's wording of one mail.",
        params: r#"{"organizer_id":{"type":"integer"},"kind":{"type":"string"}}"#,
        required: &["organizer_id", "kind"],
    },
    Tool {
        name: "mail_preview",
        right: Some(EVENTS_MANAGE),
        description: "One mail filled with invented values; subject and body preview a draft without saving it.",
        params: r#"{"organizer_id":{"type":"integer"},"kind":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}}"#,
        required: &["organizer_id", "kind"],
    },
    Tool {
        name: "event_mail_send",
        right: Some(EVENTS_MANAGE),
        description: "Send a mail to everyone with a reserved or paid place of a published event: kind message, changed or called_off, with your message. It only sends the mail; orders and sale stay as they are. Ask the person first.",
        params: r#"{"id":{"type":"integer"},"kind":{"type":"string","enum":["message","changed","called_off"]},"message":{"type":"string"},"confirm":{"type":"boolean","description":"true only after the person agreed"}}"#,
        required: &["id", "kind", "message", "confirm"],
    },
    Tool {
        name: "customer_groups_list",
        right: Some(CUSTOMERS_MANAGE),
        description: "Customer groups of an organizer with their members and prices, and the upcoming events with ticket types a price can be set for. Prices are in cents.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "customer_group_save",
        right: Some(CUSTOMERS_MANAGE),
        description: "Create a customer group (organizer_id), or rename one (id).",
        params: r#"{"id":{"type":"integer"},"organizer_id":{"type":"integer"},"name":{"type":"string"}}"#,
        required: &["name"],
    },
    Tool {
        name: "customer_group_delete",
        right: Some(CUSTOMERS_MANAGE),
        description: "Delete a customer group; its members pay the regular price again. Ask first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "order_paid",
        right: Some(PAYMENTS_MANAGE),
        description: "Record that the full amount of an open order arrived. The order page then shows it as paid, and the buyer is mailed if a mail server is set up (payments_read: mails). Ask the person first. Way back: order_payment_undo.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "customer_group_price_set",
        right: Some(CUSTOMERS_MANAGE),
        description: "Price in cents, including tax, of a ticket type for a customer group (id). price_cents null takes the group price away.",
        params: r#"{"id":{"type":"integer"},"ticket_type_id":{"type":"integer"},"price_cents":{"type":["integer","null"]}}"#,
        required: &["id", "ticket_type_id", "price_cents"],
    },
    Tool {
        name: "customer_group_assign",
        right: Some(CUSTOMERS_MANAGE),
        description: "Put the buyer with this email address into a customer group (group_id), or out of any (group_id null). Their prices apply once they have signed in with the address.",
        params: r#"{"organizer_id":{"type":"integer"},"email":{"type":"string"},"group_id":{"type":["integer","null"]}}"#,
        required: &["organizer_id", "email", "group_id"],
    },
    Tool {
        name: "order_payment_undo",
        right: Some(PAYMENTS_MANAGE),
        description: "Take back the payment of an order (by hand or from a statement); it is open again. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "order_cancel",
        right: Some(PAYMENTS_MANAGE),
        description: "Cancel an open or paid order: places become free and a cancellation invoice is issued and mailed to the buyer if a mail server is set up. Cannot be undone. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "order_refunded",
        right: Some(PAYMENTS_MANAGE),
        description: "Record that the person transferred back the amount due for this order. Ask the person first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "order_reminder",
        right: Some(PAYMENTS_MANAGE),
        description: "Recipient, subject and text of a payment reminder for an open order. Nothing is sent: the person sends it.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "order_reminder_noted",
        right: Some(PAYMENTS_MANAGE),
        description: "Note that the person sent the reminder.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "statement_import",
        right: Some(PAYMENTS_MANAGE),
        description: "Read a bank statement (content of a CAMT XML or CSV file): orders whose invoice number and amount fit are marked paid, the rest is kept to check. Buyers of orders marked paid are mailed if a mail server is set up. The same booking is never taken twice.",
        params: r#"{"organizer_id":{"type":"integer"},"content":{"type":"string"}}"#,
        required: &["organizer_id", "content"],
    },
    Tool {
        name: "transaction_assign",
        right: Some(PAYMENTS_MANAGE),
        description: "Give a booking to an order (order_id or invoice number). An open order is then paid, also if the amount is lower (the difference stays visible); for any other the money is due back. The buyer of an order that becomes paid is mailed if a mail server is set up. Ask the person first.",
        params: r#"{"id":{"type":"integer"},"order_id":{"type":"integer"},"number":{"type":"string"},"confirm":{"type":"boolean","description":"true only after the person agreed"}}"#,
        required: &["id", "confirm"],
    },
    Tool {
        name: "transaction_unassign",
        right: Some(PAYMENTS_MANAGE),
        description: "Way back of transaction_assign: take this one booking off its order. Other money recorded for the order stays. Ask the person first.",
        params: r#"{"id":{"type":"integer"},"confirm":{"type":"boolean","description":"true only after the person agreed"}}"#,
        required: &["id", "confirm"],
    },
    Tool {
        name: "transaction_dismiss",
        right: Some(PAYMENTS_MANAGE),
        description: "Set a booking aside that concerns no order. Way back: transaction_restore.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "transaction_restore",
        right: Some(PAYMENTS_MANAGE),
        description: "Bring a booking back that was set aside.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "invoices_list",
        right: Some(ORDERS_VIEW),
        description: "Invoices and cancellation invoices of an organizer, newest first. PDF files are downloaded in the interface.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "invoices_export",
        right: Some(PAYMENTS_MANAGE),
        description: "All invoices of an organizer as CSV text for bookkeeping.",
        params: r#"{"organizer_id":{"type":"integer"}}"#,
        required: &["organizer_id"],
    },
    Tool {
        name: "settings_read",
        right: Some(SETTINGS_MANAGE),
        description: "Read the settings.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "settings_save",
        right: Some(SETTINGS_MANAGE),
        description: "Change the display name of the system.",
        params: r#"{"app_name":{"type":"string"}}"#,
        required: &["app_name"],
    },
    Tool {
        name: "users_list",
        right: Some(USERS_MANAGE),
        description: "All people with their groups.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "user_create",
        right: Some(USERS_MANAGE),
        description: "Add a person. Returns a one-time link to choose a password; hand it to that person only.",
        params: r#"{"email":{"type":"string"},"name":{"type":"string"},"group_ids":{"type":"array","items":{"type":"integer"}}}"#,
        required: &["email", "name"],
    },
    Tool {
        name: "user_update",
        right: Some(USERS_MANAGE),
        description: "Change name, email, groups or block a person. Omitted fields stay.",
        params: r#"{"id":{"type":"integer"},"email":{"type":"string"},"name":{"type":"string"},"group_ids":{"type":"array","items":{"type":"integer"}},"disabled":{"type":"boolean"}}"#,
        required: &["id"],
    },
    Tool {
        name: "user_delete",
        right: Some(USERS_MANAGE),
        description: "Delete a person for good. Ask first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
    Tool {
        name: "user_password_link",
        right: Some(USERS_MANAGE),
        description: "New one-time password link for a person; older links stop working.",
        params: ID,
        required: &["id"],
    },
    Tool {
        name: "groups_list",
        right: Some(USERS_MANAGE),
        description: "Groups with rights and number of members, plus all available rights.",
        params: "{}",
        required: &[],
    },
    Tool {
        name: "group_save",
        right: Some(USERS_MANAGE),
        description: "Create a group, or change it when id is given. With organizer_id a new group is a role of that organizer only.",
        params: r#"{"id":{"type":"integer"},"name":{"type":"string"},"rights":{"type":"array","items":{"type":"string"}},"organizer_id":{"type":"integer"}}"#,
        required: &["name", "rights"],
    },
    Tool {
        name: "group_delete",
        right: Some(USERS_MANAGE),
        description: "Delete a group. Ask first.",
        params: CONFIRM,
        required: &["id", "confirm"],
    },
];

const PROTOCOL: &str = "2025-06-18";

/// Answer for one JSON-RPC message; `None` for notifications.
pub async fn handle(app: &App, actor: &Actor, message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let title = settings::app_name(&app.db)
                .await
                .unwrap_or_else(|_| settings::DEFAULT_APP_NAME.into());
            Ok(json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "bestix", "title": title, "version": crate::version()},
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": list(actor)})),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let (text, failed) = match call(app, actor, name, &params["arguments"]).await {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e.message().to_string(), true),
            };
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
        }
        _ => Err(json!({"code": -32601, "message": "method not found"})),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}

fn visible<'a>(actor: &'a Actor) -> impl Iterator<Item = &'static Tool> + 'a {
    TOOLS
        .iter()
        .filter(|t| t.right.is_none_or(|r| actor.has_anywhere(r)))
}

fn list(actor: &Actor) -> Vec<Value> {
    visible(actor)
        .map(|t| {
            let properties: Value = serde_json::from_str(t.params).unwrap_or_default();
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": {"type": "object", "properties": properties, "required": t.required},
            })
        })
        .collect()
}

fn text<'a>(a: &'a Value, field: &str) -> Result<&'a str> {
    a[field]
        .as_str()
        .ok_or(Error::Invalid("Eine Angabe fehlt."))
}

fn number(a: &Value, field: &str) -> Result<u64> {
    a[field]
        .as_u64()
        .ok_or(Error::Invalid("Eine Nummer fehlt."))
}

/// An optional argument: absent and `null` mean "not given"; a value of the wrong kind is an error, never ignored.
fn optional<T: DeserializeOwned>(a: &Value, field: &str) -> Result<Option<T>> {
    Option::<T>::deserialize(&a[field])
        .map_err(|_| Error::Invalid("Eine Angabe hat die falsche Art."))
}

fn confirmed(a: &Value) -> Result<()> {
    if a["confirm"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(Error::Invalid(
            "Bitte erst mit der Person klären und dann mit confirm: true wiederholen.",
        ))
    }
}

async fn call(app: &App, actor: &Actor, name: &str, a: &Value) -> Result<Value> {
    if !visible(actor).any(|t| t.name == name) {
        return Err(Error::Forbidden(
            "Dieses Werkzeug gibt es nicht oder das Recht dafür fehlt.",
        ));
    }
    let (db, url) = (&app.db, app.config.public_url.as_str());
    Ok(match name {
        "service_status" => app.status().await?,
        "account_read" => json!(accounts::user(db, actor.user_id).await?),
        "account_rename" => {
            accounts::rename_self(db, actor.user_id, text(a, "name")?).await?;
            json!({"ok": true})
        }
        "tokens_list" => json!(accounts::tokens(db, actor.user_id).await?),
        "token_revoke" => {
            confirmed(a)?;
            accounts::revoke_token(db, actor.user_id, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "organizers_list" => json!(organizers::visible(db, actor).await?),
        "organizer_rename" => {
            let conn = &mut *db.acquire().await?;
            organizers::rename(conn, actor, number(a, "id")?, text(a, "name")?).await?;
            json!({"ok": true})
        }
        "organizer_shop_read" => shop::settings_view(db, actor, number(a, "id")?, url).await?,
        "organizer_shop_save" => {
            let id = number(a, "id")?;
            let mut current = json!(shop::settings(db, actor, id).await?);
            for (field, value) in current.as_object_mut().into_iter().flatten() {
                if !a[field.as_str()].is_null() {
                    *value = a[field.as_str()].clone();
                }
            }
            let new = shop::Settings::deserialize(&current)
                .map_err(|_| Error::Invalid("Eine Angabe hat die falsche Art."))?;
            shop::save_settings(&mut *db.acquire().await?, actor, id, url, &new).await?;
            json!({"ok": true})
        }
        "organizer_domain_check" => shop::check_domain(db, actor, number(a, "id")?, url).await?,
        "documents_read" => documents::read(db, actor, number(a, "organizer_id")?).await?,
        "document_save" => {
            let (organizer, kind) = (number(a, "organizer_id")?, text(a, "kind")?);
            let read = documents::read(db, actor, organizer).await?;
            let mut current = read["designs"][kind].clone();
            for (field, value) in current.as_object_mut().ok_or(Error::NotFound)? {
                if !a[field.as_str()].is_null() {
                    *value = a[field.as_str()].clone();
                }
            }
            let new = Design::deserialize(&current)
                .map_err(|_| Error::Invalid("Eine Angabe hat die falsche Art."))?;
            documents::save(db, actor, organizer, kind, &new).await?;
            json!({"ok": true})
        }
        "document_preview" => {
            let (organizer, kind) = (number(a, "organizer_id")?, text(a, "kind")?);
            let read = documents::read(db, actor, organizer).await?;
            let design =
                Design::deserialize(&read["designs"][kind]).map_err(|_| Error::NotFound)?;
            let pages = documents::preview(db, actor, organizer, kind, &design).await?;
            let words: Vec<String> = pages
                .iter()
                .flat_map(|p| &p.items)
                .filter_map(|i| match i {
                    Item::Text { value, .. } => Some(value.clone()),
                    _ => None,
                })
                .collect();
            json!({"pages": pages.len(), "text": words})
        }
        "font_add" => {
            let organizer = number(a, "organizer_id")?;
            let id = documents::add_font(db, actor, organizer, text(a, "name")?, text(a, "data")?)
                .await?;
            json!({"id": id})
        }
        "font_remove" => {
            confirmed(a)?;
            documents::remove_font(db, actor, number(a, "organizer_id")?, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "events_list" => json!(events::list(db, actor, number(a, "organizer_id")?).await?),
        "event_read" => {
            shop::event_view(db, &app.config.public_url, actor, number(a, "id")?).await?
        }
        "event_save" => {
            let input = EventInput::deserialize(a)
                .map_err(|_| Error::Invalid("Eine Angabe fehlt oder hat die falsche Art."))?;
            let id: Option<u64> = optional(a, "id")?;
            let organizer = optional(a, "organizer_id")?.unwrap_or_default();
            let id = events::save(db, actor, organizer, id, &input).await?;
            json!({"id": id})
        }
        "event_publish" => {
            confirmed(a)?;
            let id = number(a, "id")?;
            events::publish(db, actor, id).await?;
            json!({"ok": true, "warnings": shop::event_warnings(db, actor, id).await?})
        }
        "report_read" => {
            let organizer = number(a, "organizer_id")?;
            let event = optional(a, "event_id")?;
            let compare = optional(a, "compare_id")?;
            reports::read(db, &app.config, actor, organizer, event, compare).await?
        }
        "report_tiles_save" => {
            let tiles: Vec<String> = optional(a, "tiles")?.unwrap_or_default();
            let wide: Vec<String> = optional(a, "wide")?.unwrap_or_default();
            reports::save_tiles(db, actor, &tiles, &wide).await?;
            json!({"ok": true})
        }
        "report_weekly_set" => {
            let enabled: bool =
                optional(a, "enabled")?.ok_or(Error::Invalid("Eine Angabe fehlt."))?;
            reports::set_weekly(db, actor, number(a, "organizer_id")?, enabled).await?;
            json!({"ok": true})
        }
        "campaign_link_create" => {
            let event = number(a, "event_id")?;
            reports::create_link(db, url, actor, event, text(a, "name")?).await?
        }
        "campaign_link_rename" => {
            reports::rename_link(db, actor, number(a, "id")?, text(a, "name")?).await?;
            json!({"ok": true})
        }
        "campaign_link_delete" => {
            confirmed(a)?;
            reports::delete_link(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "mails_read" => {
            let configured = app.config.mail.is_some();
            mails::read(db, actor, number(a, "organizer_id")?, configured).await?
        }
        "mail_save" => {
            let new = mails::Wording::deserialize(a)
                .map_err(|_| Error::Invalid("Eine Angabe hat die falsche Art."))?;
            let organizer = number(a, "organizer_id")?;
            mails::save(db, actor, organizer, text(a, "kind")?, &new).await?;
            json!({"ok": true})
        }
        "mail_reset" => {
            mails::reset(db, actor, number(a, "organizer_id")?, text(a, "kind")?).await?;
            json!({"ok": true})
        }
        "mail_preview" => {
            let draft = mails::Wording::deserialize(a)
                .map_err(|_| Error::Invalid("Eine Angabe hat die falsche Art."))?;
            let organizer = number(a, "organizer_id")?;
            mails::preview(db, actor, organizer, text(a, "kind")?, &draft).await?
        }
        "event_mail_send" => {
            confirmed(a)?;
            let recipients = mails::send_to_all(
                db,
                &app.config.data_key,
                actor,
                number(a, "id")?,
                text(a, "kind")?,
                text(a, "message")?,
                app.config.mail.is_some(),
            )
            .await?;
            json!({"ok": true, "recipients": recipients})
        }
        "customer_groups_list" => {
            let organizer = number(a, "organizer_id")?;
            customer_groups::list(db, &app.config.data_key, actor, organizer).await?
        }
        "customer_group_save" => {
            let organizer = optional(a, "organizer_id")?.unwrap_or_default();
            let id = optional(a, "id")?;
            json!({"id": customer_groups::save(db, actor, organizer, id, text(a, "name")?).await?})
        }
        "customer_group_delete" => {
            confirmed(a)?;
            customer_groups::delete(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "customer_group_price_set" => {
            let (group, ticket) = (number(a, "id")?, number(a, "ticket_type_id")?);
            let price = optional(a, "price_cents")?;
            customer_groups::set_price(db, actor, group, ticket, price).await?;
            json!({"ok": true})
        }
        "customer_group_assign" => {
            let organizer = number(a, "organizer_id")?;
            let group = optional(a, "group_id")?;
            let key = &app.config.data_key;
            customer_groups::assign(db, key, actor, organizer, text(a, "email")?, group).await?;
            json!({"ok": true})
        }
        "payments_read" => {
            let organizer = number(a, "organizer_id")?;
            json!(
                payments::overview(
                    db,
                    &app.config.data_key,
                    actor,
                    organizer,
                    app.config.mail.is_some()
                )
                .await?
            )
        }
        "order_paid" => {
            confirmed(a)?;
            orders::mark_paid(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "order_payment_undo" => {
            confirmed(a)?;
            payments::take_back(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "order_cancel" => {
            confirmed(a)?;
            orders::cancel(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "order_refunded" => {
            confirmed(a)?;
            payments::refunded(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "order_reminder" => {
            let id = number(a, "id")?;
            json!(payments::reminder(db, &app.config.data_key, actor, id).await?)
        }
        "order_reminder_noted" => {
            payments::reminded(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "statement_import" => {
            let organizer = number(a, "organizer_id")?;
            let file = text(a, "content")?.as_bytes();
            json!(payments::import(db, &app.config.data_key, actor, organizer, file).await?)
        }
        "transaction_assign" => {
            confirmed(a)?;
            let target = payments::Target {
                order_id: optional(a, "order_id")?,
                number: optional(a, "number")?,
            };
            payments::assign(db, &app.config.data_key, actor, number(a, "id")?, &target).await?;
            json!({"ok": true})
        }
        "transaction_unassign" => {
            confirmed(a)?;
            payments::unassign(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "transaction_dismiss" => {
            payments::set_aside(db, actor, number(a, "id")?, true).await?;
            json!({"ok": true})
        }
        "transaction_restore" => {
            payments::set_aside(db, actor, number(a, "id")?, false).await?;
            json!({"ok": true})
        }
        "invoices_list" => {
            let organizer = number(a, "organizer_id")?;
            json!(invoices::list(db, &app.config.data_key, actor, organizer).await?)
        }
        "invoices_export" => {
            let organizer = number(a, "organizer_id")?;
            json!({"csv": invoices::export_csv(db, &app.config.data_key, actor, organizer).await?})
        }
        "settings_read" => json!({"app_name": settings::app_name(db).await?}),
        "settings_save" => {
            let conn = &mut *db.acquire().await?;
            settings::set_app_name(conn, actor, text(a, "app_name")?).await?;
            json!({"ok": true})
        }
        "users_list" => json!(accounts::users(db, actor).await?),
        "user_create" => {
            let groups: Vec<u64> = optional(a, "group_ids")?.unwrap_or_default();
            let (id, link) =
                accounts::create_user(db, actor, text(a, "email")?, text(a, "name")?, &groups, url)
                    .await?;
            json!({"id": id, "link": link})
        }
        "user_update" => {
            let id = number(a, "id")?;
            actor.require(USERS_MANAGE)?;
            let old = accounts::user(db, id).await?;
            let email: Option<String> = optional(a, "email")?;
            let name: Option<String> = optional(a, "name")?;
            let groups: Vec<u64> = optional(a, "group_ids")?.unwrap_or(old.group_ids);
            let change = UserChange {
                email: email.as_deref().unwrap_or(&old.email),
                name: name.as_deref().unwrap_or(&old.name),
                disabled: optional(a, "disabled")?.unwrap_or(old.disabled),
                group_ids: &groups,
            };
            accounts::update_user(db, actor, id, change).await?;
            json!({"ok": true})
        }
        "user_delete" => {
            confirmed(a)?;
            accounts::delete_user(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        "user_password_link" => {
            json!({"link": accounts::password_link(db, actor, number(a, "id")?, url).await?})
        }
        "groups_list" => json!({
            "groups": accounts::groups(db, actor).await?,
            "rights": accounts::right_list(),
        }),
        "group_save" => {
            let rights: Vec<String> = serde_json::from_value(a["rights"].clone())
                .map_err(|_| Error::Invalid("Die Rechte fehlen."))?;
            let id = accounts::save_group(
                db,
                actor,
                optional(a, "id")?,
                text(a, "name")?,
                &rights,
                optional(a, "organizer_id")?,
            )
            .await?;
            json!({"id": id})
        }
        "group_delete" => {
            confirmed(a)?;
            accounts::delete_group(db, actor, number(a, "id")?).await?;
            json!({"ok": true})
        }
        _ => return Err(Error::NotFound),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_valid_schema() {
        for t in TOOLS {
            let p: Value =
                serde_json::from_str(t.params).unwrap_or_else(|e| panic!("{}: {e}", t.name));
            for r in t.required {
                assert!(p.get(r).is_some(), "{}: {r}", t.name);
            }
        }
    }
}
