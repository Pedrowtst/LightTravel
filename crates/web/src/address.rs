// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where Lightsuit may go: over a safe connection, or to a server on this very computer. As in _get() of update.py.

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub safe: bool,
    pub host: String,
    pub port: u16,
    /// With what is asked for behind it.
    pub path: String,
}

impl Address {
    /// Nothing for any other address. wss and ws are for web sockets what https and http are for requests.
    pub fn of(url: &str) -> Option<Address> {
        let kinds = [("https://", true), ("wss://", true), ("http://", false), ("ws://", false)];
        let (rest, safe) = kinds.iter().find_map(|(kind, safe)| Some((url.strip_prefix(kind)?, *safe)))?;
        let (place, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let (host, port) = match place.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None if safe => (place, 443),
            None => return None,
        };
        // A name in front of the host, as in "http://127.0.0.1:80@somewhere", would lead away from here.
        let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
        let there = Address { safe, host: host.to_owned(), port, path: String::new() };
        (plain && (safe || host == "127.0.0.1")).then_some(there)?.with(path)
    }

    /// Where an answer of this server sends us on to. Never from a safe place to one that is not.
    pub fn onward(&self, to: &str) -> Option<Address> {
        let there = if to.starts_with('/') && !to.starts_with("//") { self.clone().with(to) } else { Address::of(to) };
        there.filter(|there| there.safe || !self.safe)
    }

    fn with(mut self, path: &str) -> Option<Address> {
        let path = path.split('#').next()?;
        self.path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
        path.bytes().all(|b| b.is_ascii_graphic()).then_some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_connections_and_this_computer() {
        for url in [
            "http://example.com/latest.json",
            "http://localhost:80/",
            "http://127.0.0.1/",
            "http://127.0.0.1:80@example.com/",
            "http://127.0.0.1:80.example.com/",
            "http://127.0.0.10:80/",
            "https://name:word@example.com/",
            "https://example.com\\@127.0.0.1/",
            "https://exa mple.com/",
            "https://example.com/a b",
            "https://example.com/\r\nHost: other",
            "https://example.com:0x50/",
            "https:///path",
            "ws://example.com/",
            "HTTPS://example.com/",
            "ftp://example.com/",
            "file:///c:/windows",
            "example.com",
            "",
        ] {
            assert_eq!(Address::of(url), None, "{url}");
        }
    }

    #[test]
    fn its_parts() {
        let parts = |url: &str| Address::of(url).map(|a| (a.safe, a.host, a.port, a.path)).unwrap();
        let is = |safe: bool, host: &str, port: u16, path: &str| (safe, host.to_owned(), port, path.to_owned());
        assert_eq!(parts("https://api.github.com"), is(true, "api.github.com", 443, "/"));
        assert_eq!(parts("https://a-b.example:8443/v1/x?y=1#z"), is(true, "a-b.example", 8443, "/v1/x?y=1"));
        assert_eq!(parts("https://example.com?y=1"), is(true, "example.com", 443, "/?y=1"));
        assert_eq!(parts("http://127.0.0.1:11434/v1"), is(false, "127.0.0.1", 11434, "/v1"));
        assert_eq!(parts("wss://example.com/ws/a.b"), is(true, "example.com", 443, "/ws/a.b"));
        assert_eq!(parts("ws://127.0.0.1:9/"), is(false, "127.0.0.1", 9, "/"));
    }

    #[test]
    fn sent_on() {
        let from = Address::of("https://github.com/a/latest").unwrap();
        let to = |to: &str| from.onward(to).map(|a| (a.host, a.path));
        assert_eq!(to("/b?c=d"), Some(("github.com".into(), "/b?c=d".into())));
        assert_eq!(to("https://objects.example/x"), Some(("objects.example".into(), "/x".into())));
        assert_eq!(to("http://github.com/b"), None);
        assert_eq!(to("http://127.0.0.1:80/b"), None);
        assert_eq!(to("//example.com/b"), None);
        assert_eq!(to("b"), None);
    }
}
