// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where Lightsuit may go: over a safe connection, or to a server on this very computer, as in _get() of update.py. Only an
//! address that the person has chosen by hand may be any other one, as in judge.py.

use std::net::Ipv6Addr;

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub safe: bool,
    /// On this very computer.
    pub here: bool,
    pub host: String,
    pub port: u16,
    /// With what is asked for behind it.
    pub path: String,
}

impl Address {
    /// Nothing for one that is neither safe nor on this computer.
    pub fn of(url: &str) -> Option<Address> {
        Address::chosen(url).filter(|there| there.safe || there.here)
    }

    /// Any address that makes sense. wss and ws are for web sockets what https and http are for requests.
    pub fn chosen(url: &str) -> Option<Address> {
        let (kind, rest) = url.split_once("://")?;
        let safe = match &*kind.to_ascii_lowercase() {
            "https" | "wss" => true,
            "http" | "ws" => false,
            _ => return None,
        };
        let (place, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        // An address such as [::1] has colons of its own.
        let (host, port) = match place.rsplit_once(':').filter(|_| !place.ends_with(']')) {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (place, if safe { 443 } else { 80 }),
        };
        let host = host.to_ascii_lowercase();
        let long = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).map(str::parse::<Ipv6Addr>);
        // A name in front of the host, as in "http://127.0.0.1:80@somewhere", would lead away from here.
        let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
        let here = ["127.0.0.1", "localhost"].contains(&&*host) || long == Some(Ok(Ipv6Addr::LOCALHOST));
        let there = Address { safe, here, host, port, path: String::new() };
        (plain || matches!(long, Some(Ok(_)))).then_some(there)?.with(path)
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
    fn only_what_the_person_has_chosen_may_be_anywhere() {
        for url in [
            "http://example.com/latest.json",
            "http://192.168.1.20:11434/v1",
            "http://[fd00::20]:11434/v1",
            "http://my_nas/v1",
            "http://127.0.0.10:80/",
            "http://127.0.0.1.example.com/",
            "http://localhost.example.com:80/",
            "ws://example.com/",
        ] {
            assert_eq!(Address::of(url), None, "{url}");
            assert!(Address::chosen(url).is_some_and(|there| !there.safe && !there.here), "{url}");
        }
    }

    #[test]
    fn this_computer_has_three_names() {
        for host in ["127.0.0.1", "localhost", "LocalHost", "[::1]", "[0:0:0:0:0:0:0:1]"] {
            for url in [format!("http://{host}:11434/v1"), format!("ws://{host}/"), format!("https://{host}")] {
                assert!(Address::of(&url).is_some_and(|there| there.here), "{url}");
            }
        }
        assert!(!Address::of("https://example.com").unwrap().here);
    }

    #[test]
    fn what_makes_no_sense_or_leads_elsewhere() {
        for url in [
            "http://127.0.0.1:80@example.com/",
            "http://127.0.0.1:80.example.com/",
            "http://localhost@example.com/",
            "http://[::1]@example.com/",
            "http://[::1].example.com/",
            "http://[::1/",
            "http://::1/",
            "http://[127.0.0.1]/",
            "https://name:word@example.com/",
            "https://example.com\\@127.0.0.1/",
            "https://exa mple.com/",
            "https://example.com/a b",
            "https://example.com/\r\nHost: other",
            "https://example.com:0x50/",
            "https://example.com:99999/",
            "https:///path",
            "http://:80/",
            "ftp://example.com/",
            "file:///c:/windows",
            "localhost:11434/v1",
            "example.com",
            "",
        ] {
            assert_eq!(Address::chosen(url), None, "{url}");
        }
    }

    #[test]
    fn its_parts() {
        let parts = |url: &str| Address::chosen(url).map(|a| (a.safe, a.host, a.port, a.path)).unwrap();
        let is = |safe: bool, host: &str, port: u16, path: &str| (safe, host.to_owned(), port, path.to_owned());
        assert_eq!(parts("https://api.github.com"), is(true, "api.github.com", 443, "/"));
        assert_eq!(parts("https://a-b.example:8443/v1/x?y=1#z"), is(true, "a-b.example", 8443, "/v1/x?y=1"));
        assert_eq!(parts("https://example.com?y=1"), is(true, "example.com", 443, "/?y=1"));
        assert_eq!(parts("http://127.0.0.1:11434/v1"), is(false, "127.0.0.1", 11434, "/v1"));
        assert_eq!(parts("wss://example.com/ws/a.b"), is(true, "example.com", 443, "/ws/a.b"));
        assert_eq!(parts("ws://127.0.0.1:9/"), is(false, "127.0.0.1", 9, "/"));
        assert_eq!(parts("HTTP://LocalHost/V1"), is(false, "localhost", 80, "/V1"));
        assert_eq!(parts("http://[fd00::20]:11434/v1"), is(false, "[fd00::20]", 11434, "/v1"));
        assert_eq!(parts("http://[::1]"), is(false, "[::1]", 80, "/"));
    }

    #[test]
    fn sent_on() {
        let from = Address::of("https://github.com/a/latest").unwrap();
        let to = |to: &str| from.onward(to).map(|a| (a.host, a.path));
        assert_eq!(to("/b?c=d"), Some(("github.com".into(), "/b?c=d".into())));
        assert_eq!(to("https://objects.example/x"), Some(("objects.example".into(), "/x".into())));
        assert_eq!(to("http://github.com/b"), None);
        assert_eq!(to("http://127.0.0.1:80/b"), None);
        assert_eq!(to("http://localhost/b"), None);
        assert_eq!(to("//example.com/b"), None);
        assert_eq!(to("b"), None);
    }
}
