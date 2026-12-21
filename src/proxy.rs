//! Client address behind reverse proxies. `X-Forwarded-For` only counts when the direct peer is trusted:
//! loopback, private networks (the proxy next to the container) or `BESTIX_TRUSTED_PROXIES`.
//! Simplified from newsletter-rs (MIT, see NOTICE).

use std::net::IpAddr;

#[derive(Clone, Default)]
pub struct TrustedProxies(Vec<IpAddr>);

impl TrustedProxies {
    /// Comma separated list of addresses.
    pub fn parse(list: &str) -> Result<Self, String> {
        list.split(',')
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(|e| {
                e.parse()
                    .map_err(|_| format!("BESTIX_TRUSTED_PROXIES: not an address: {e:?}"))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    fn trusts(&self, ip: IpAddr) -> bool {
        let private = match ip.to_canonical() {
            IpAddr::V4(v) => v.is_loopback() || v.is_private(),
            IpAddr::V6(v) => v.is_loopback() || v.is_unique_local(),
        };
        private || self.0.contains(&ip.to_canonical())
    }

    /// Right-most address in the chain that is not itself a trusted proxy.
    pub fn client_ip<'a>(
        &self,
        peer: IpAddr,
        forwarded: impl DoubleEndedIterator<Item = &'a str>,
    ) -> IpAddr {
        let mut current = peer;
        for entry in forwarded.flat_map(|h| h.split(',')).rev() {
            if !self.trusts(current) {
                break;
            }
            match entry.trim().parse() {
                Ok(ip) => current = ip,
                Err(_) => break,
            }
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(list: &str, peer: &str, chain: &[&str]) -> String {
        let p = TrustedProxies::parse(list).unwrap();
        p.client_ip(peer.parse().unwrap(), chain.iter().copied())
            .to_string()
    }

    #[test]
    fn forged_headers_from_a_public_peer_are_ignored() {
        assert_eq!(client("", "203.0.113.9", &["198.51.100.1"]), "203.0.113.9");
    }

    #[test]
    fn the_address_before_the_trusted_chain_counts() {
        assert_eq!(
            client("", "127.0.0.1", &["1.2.3.4, 198.51.100.7"]),
            "198.51.100.7"
        );
        assert_eq!(
            client("203.0.113.1", "10.0.0.2", &["198.51.100.7, 203.0.113.1"]),
            "198.51.100.7"
        );
        assert_eq!(client("", "127.0.0.1", &["nonsense"]), "127.0.0.1");
    }

    #[test]
    fn invalid_list_is_rejected() {
        assert!(TrustedProxies::parse("proxy.local").is_err());
    }
}
