//! `bestix healthcheck`: asks `/ready` of the running service. The runtime image has neither shell nor curl.
//! From newsletter-rs (MIT, see NOTICE).

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Placeholder listen addresses (`0.0.0.0`, `[::]`) are reached through loopback.
pub fn target(listen: &str) -> Result<String, String> {
    let addr: std::net::SocketAddr = listen
        .parse()
        .map_err(|_| format!("invalid BESTIX_LISTEN: {listen:?}"))?;
    let ip = match addr.ip() {
        std::net::IpAddr::V4(v) if v.is_unspecified() => std::net::Ipv4Addr::LOCALHOST.into(),
        std::net::IpAddr::V6(v) if v.is_unspecified() => std::net::Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    Ok(std::net::SocketAddr::new(ip, addr.port()).to_string())
}

/// `Ok` only for status 200.
pub async fn check(listen: &str) -> Result<(), String> {
    let target = target(listen)?;
    let request = async {
        let mut s = tokio::net::TcpStream::connect(&target).await?;
        s.write_all(b"GET /ready HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut answer = Vec::new();
        s.read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    };
    let answer = tokio::time::timeout(std::time::Duration::from_secs(5), request)
        .await
        .map_err(|_| format!("{target}: no answer within 5 s"))?
        .map_err(|e| format!("{target}: {e}"))?;
    let text = String::from_utf8_lossy(&answer);
    let line = text.lines().next().unwrap_or_default();
    match line.split_whitespace().nth(1) {
        Some("200") => Ok(()),
        _ => Err(format!("{target}/ready: {line:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_becomes_loopback() {
        assert_eq!(target("0.0.0.0:8080").unwrap(), "127.0.0.1:8080");
        assert_eq!(target("[::]:9000").unwrap(), "[::1]:9000");
        assert!(target("no-port").is_err());
    }
}
