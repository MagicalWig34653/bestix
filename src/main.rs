//! Command line: serve (default), `healthcheck`, `user create`, `user link`, `--version`.

use bestix::config::{self, Config};
use bestix::{accounts, healthcheck, web};
use sqlx::MySqlPool;
use sqlx::mysql::MySqlPoolOptions;
use std::net::SocketAddr;
use std::process::ExitCode;

const USAGE: &str = "usage: bestix [serve | healthcheck | --version | \
user create --email ADDRESS --name NAME [--admin] | user link --email ADDRESS]";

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
        ["user", action @ ("create" | "link"), rest @ ..] => user(action, rest).await,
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
                sqlx::migrate!()
                    .run(&db)
                    .await
                    .map_err(|e| format!("migration failed: {e}"))?;
                return Ok(db);
            }
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    Err(format!("database not reachable: {last}"))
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
