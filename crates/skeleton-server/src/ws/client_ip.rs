//! Client IP selection for requester-scoped rate limits.
//!
//! The client IP is the TCP socket peer unless hosted mode runs with
//! `LOCALCHAT_TRUSTED_PROXY_HOPS` set to a hop count `N` from 1 to 4. Then it
//! is the `N`th `X-Forwarded-For` entry counted from the right, where `N` is
//! the number of proxies Render places in front of the service. Repeated
//! headers are read as one comma-joined list in request order. Entries left
//! of the `N`th are client-supplied and never read. When the list has fewer
//! than `N` entries, or the `N`th entry is not a valid IP address, the socket
//! peer is used instead.

use std::net::IpAddr;

/// The forwarding header Render's proxy appends to.
pub(crate) const FORWARDED_FOR: &str = "X-Forwarded-For";

/// Returns the client IP for rate limiting.
///
/// `forwarded` holds every `X-Forwarded-For` header value in request order.
/// It is ignored when `proxy_hops` is 0, which configuration enforces in
/// local mode.
pub(crate) fn client_ip<'a>(
    socket: Option<IpAddr>,
    forwarded: impl IntoIterator<Item = &'a str>,
    proxy_hops: u8,
) -> Option<IpAddr> {
    if proxy_hops == 0 {
        return socket;
    }
    let entries: Vec<&str> = forwarded
        .into_iter()
        .flat_map(|value| value.split(','))
        .collect();
    entries
        .iter()
        .rev()
        .nth(usize::from(proxy_hops) - 1)
        .and_then(|entry| entry.trim().parse::<IpAddr>().ok())
        .or(socket)
}

#[cfg(test)]
mod tests {
    use super::client_ip;
    use std::net::IpAddr;

    fn ip(text: &str) -> Option<IpAddr> {
        text.parse().ok()
    }

    const SOCKET: &str = "10.1.2.3";

    #[test]
    fn forwarding_headers_are_ignored_when_off() {
        let socket = ip(SOCKET);
        assert_eq!(client_ip(socket, ["203.0.113.9"], 0), socket);
        assert_eq!(client_ip(None, ["203.0.113.9"], 0), None);
    }

    #[test]
    fn one_hop_picks_the_rightmost_entry() {
        let socket = ip(SOCKET);
        let header = "198.51.100.66, spoofed, 203.0.113.9";
        assert_eq!(client_ip(socket, [header], 1), ip("203.0.113.9"));
        // Repeated headers are read as one list in request order.
        assert_eq!(
            client_ip(socket, ["198.51.100.66", "203.0.113.9"], 1),
            ip("203.0.113.9")
        );
    }

    #[test]
    fn two_hops_pick_the_second_entry_from_the_right() {
        let socket = ip(SOCKET);
        let header = "198.51.100.66, 192.0.2.7, 203.0.113.9, 10.0.0.5";
        assert_eq!(client_ip(socket, [header], 2), ip("203.0.113.9"));
        assert_eq!(
            client_ip(socket, ["198.51.100.66, 2001:db8::1", " 10.0.0.5 "], 2),
            ip("2001:db8::1")
        );
    }

    #[test]
    fn too_few_entries_fall_back_to_the_socket_address() {
        let socket = ip(SOCKET);
        let empty: [&str; 0] = [];
        assert_eq!(client_ip(socket, empty, 1), socket);
        assert_eq!(client_ip(socket, ["203.0.113.9"], 2), socket);
    }

    #[test]
    fn malformed_entry_falls_back_to_the_socket_address() {
        let socket = ip(SOCKET);
        for (header, hops) in [("", 1), ("garbage", 1), ("garbage, 10.0.0.5", 2)] {
            assert_eq!(client_ip(socket, [header], hops), socket, "{header:?}");
        }
    }
}
