//! Command line: serve (default), `migrate`, `healthcheck`, `user create`, `user link`, `organizer create`,
//! `organizer invoice-format`, `--version`.

use bestix::config::{self, Config};
use bestix::{accounts, healthcheck, mails, orders, organizers, reports, web};
use sqlx::MySqlPool;
use sqlx::mysql::MySqlPoolOptions;
use std::net::SocketAddr;
use std::process::ExitCode;

const USAGE: &str = "usage: bestix [serve | migrate | healthcheck | --version | \
user create --email ADDRESS --name NAME [--admin] | user link --email ADDRESS | \
organizer create --name NAME | organizer invoice-format --name NAME --format FORMAT]";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] | ["serve"] => serve().await,
        ["--version"] => {
            println!("bestix {}", bestix::version());
            Ok(())
        }
        ["healthcheck"] => healthcheck::check(&config::listen()).await,
        ["migrate"] => migrate().await,
        ["user", action @ ("create" | "link"), rest @ ..] => user(action, rest).await,
        ["organizer", "create", rest @ ..] => organizer(rest).await,
        ["organizer", "invoice-format", rest @ ..] => invoice_format(rest).await,
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Connects (waiting for a database that is still starting) and applies migrations.
async fn database(config: &Config) -> Result<MySqlPool, String> {
    let mut last = String::new();
    for _ in 0..30 {
        match MySqlPoolOptions::new()
            .max_connections(10)
            // A lost database is reported after seconds instead of leaving people waiting.
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(&config.database_url)
            .await
        {
            Ok(db) => {
                bestix::migrate(&db)
                    .await
                    .map_err(|e| format!("migration failed: {e}"))?;
                check_data_key(&db, config).await?;
                return Ok(db);
            }
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    Err(format!("database not reachable: {last}"))
}

/// The first start remembers which key was used; a different one would leave the stored data unreadable.
async fn check_data_key(db: &MySqlPool, config: &Config) -> Result<(), String> {
    let fingerprint = config.data_key.fingerprint();
    let failed = |e: sqlx::Error| format!("cannot check the data key: {e}");
    sqlx::query("INSERT IGNORE INTO settings (name, value) VALUES ('data_key_check', ?)")
        .bind(&fingerprint)
        .execute(db)
        .await
        .map_err(failed)?;
    let stored: String =
        sqlx::query_scalar("SELECT value FROM settings WHERE name = 'data_key_check'")
            .fetch_one(db)
            .await
            .map_err(failed)?;
    if stored == fingerprint {
        Ok(())
    } else {
        Err("BESTIX_DATA_KEY is not the key this database was written with".to_string())
    }
}

/// Applies migrations and ends; the deployment runs this before it rolls out new replicas.
async fn migrate() -> Result<(), String> {
    database(&Config::from_env()?).await?.close().await;
    Ok(())
}

/// Ends overdue reservations; safe in every replica.
async fn expire_reservations(db: MySqlPool) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
    loop {
        every.tick().await;
        if let Err(e) = orders::expire_due(&db).await {
            tracing::warn!(error = e.message(), "reservations not expired");
        }
    }
}

/// Queues what is due by the clock and sends what is queued; safe in every replica.
async fn send_mails(db: MySqlPool, config: Config) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(2));
    let mut tick = 0u32;
    loop {
        every.tick().await;
        // Due mails are looked for once a minute.
        let due = if tick.is_multiple_of(30) {
            mails::queue_due(&db).await
        } else {
            Ok(())
        };
        tick = tick.wrapping_add(1);
        let sent = mails::send_queued(&db, &config).await;
        let weekly = reports::send_weekly(&db, &config).await;
        if let Err(e) = due.and(sent).and(weekly) {
            tracing::warn!(error = e.message(), "mails not sent");
        }
    }
}

async fn serve() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let config = Config::from_env()?;
    let db = database(&config).await?;
    let listener = tokio::net::TcpListener::bind(&config.listen)
        .await
        .map_err(|e| format!("cannot listen: {e}"))?;
    tracing::info!(listen = %config.listen, version = %bestix::version(), "bestix started");
    tokio::spawn(expire_reservations(db.clone()));
    if config.mail.is_some() {
        tokio::spawn(send_mails(db.clone(), config.clone()));
    }
    let router = web::router(web::App::new(db, config));
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await
    .map_err(|e| e.to_string())
}

async fn shutdown() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate()).expect("signal handler");
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

fn option<'a>(args: &[&'a str], name: &str) -> Result<&'a str, String> {
    args.iter()
        .position(|a| *a == name)
        .and_then(|i| args.get(i + 1))
        .copied()
        .ok_or_else(|| format!("{name} is missing\n{USAGE}"))
}

async fn organizer(args: &[&str]) -> Result<(), String> {
    let config = Config::from_env()?;
    let name = option(args, "--name")?;
    let db = database(&config).await?;
    organizers::create(&db, name)
        .await
        .map_err(|e| e.message().to_string())?;
    println!("Veranstalter angelegt: {name}");
    Ok(())
}

async fn invoice_format(args: &[&str]) -> Result<(), String> {
    let config = Config::from_env()?;
    let name = option(args, "--name")?;
    let format = option(args, "--format")?;
    let db = database(&config).await?;
    organizers::set_invoice_format(&db, name, format)
        .await
        .map_err(|e| e.message().to_string())?;
    println!("Aufbau der Rechnungsnummern für {name}: {format}");
    Ok(())
}

/// The printed text is for the operator, hence German.
async fn user(action: &str, args: &[&str]) -> Result<(), String> {
    let config = Config::from_env()?;
    let email = option(args, "--email")?;
    let db = database(&config).await?;
    let link = if action == "create" {
        let admin = args.contains(&"--admin");
        accounts::cli_create_user(
            &db,
            email,
            option(args, "--name")?,
            admin,
            &config.public_url,
        )
        .await
    } else {
        accounts::cli_password_link(&db, email, &config.public_url).await
    }
    .map_err(|e| e.message().to_string())?;
    println!("Link zum Festlegen des Passworts (einmal gültig, 7 Tage):\n{link}");
    Ok(())
}
