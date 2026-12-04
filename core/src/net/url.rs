//! A web address split into the parts the HTTP layer needs. Shared by every system's HTTP code.

#[derive(Debug, Clone, PartialEq)]
pub struct Url {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(url: &str) -> Result<Url, String> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(crate::i18n::tr("err.no_http"));
        };
        let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(split);
        if authority.is_empty() || authority.contains(['@', '\\', ' ']) {
            return Err(crate::i18n::tr("err.bad_url"));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| crate::i18n::tr("err.bad_port"))?),
            None => (authority, if secure { 443 } else { 80 }),
        };
        let tail = tail.split('#').next().unwrap_or("");
        let path = if tail.starts_with('/') { tail.to_string() } else { format!("/{tail}") };
        Ok(Url { secure, host: host.to_string(), port, path })
    }

    pub fn is_loopback(&self) -> bool {
        self.host == "127.0.0.1"
    }

    pub fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        let url = Url::parse("https://mcp.deepl.com/v1/mcp").unwrap();
        assert!(url.secure && url.host == "mcp.deepl.com" && url.port == 443 && url.path == "/v1/mcp");
        assert_eq!(url.origin(), "https://mcp.deepl.com:443");
        let url = Url::parse("http://127.0.0.1:5000?a=1#x").unwrap();
        assert!(!url.secure && url.is_loopback() && url.port == 5000 && url.path == "/?a=1");
        assert!(Url::parse("file:///c:/x").is_err());
        assert!(Url::parse("https://mcp.deepl.com@evil.example/").is_err());
    }
}
