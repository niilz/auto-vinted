use super::Error;
use std::{fs, io::Write, net::SocketAddr, path::PathBuf, str::FromStr};
use subtle::ConstantTimeEq;

// Deliberately no Debug, Display or Serialize: never include the credential in reports.
pub struct SessionToken(String);
impl FromStr for SessionToken {
    type Err = &'static str;
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Ungültiger Bridge-Schlüssel");
        }
        Ok(Self(raw.to_owned()))
    }
}
impl SessionToken {
    pub fn generate() -> Result<Self, Error> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "Keine sichere Zufallsquelle")?;
        use std::fmt::Write;
        let mut hex = String::with_capacity(64);
        for b in bytes {
            write!(hex, "{b:02x}")?;
        }
        Ok(Self(hex))
    }
    pub(super) fn matches(&self, value: &str) -> bool {
        self.0.as_bytes().ct_eq(value.as_bytes()).into()
    }
    pub(super) fn header(&self) -> &str {
        &self.0
    }
    fn path() -> Result<PathBuf, Error> {
        Ok(PathBuf::from(std::env::var_os("HOME").ok_or("HOME fehlt")?)
            .join(".local/state/auto-vinted/bridge.token"))
    }
    pub fn load() -> Result<Self, Error> {
        Ok(fs::read_to_string(Self::path()?)
            .map_err(|_| "Bridge-Schlüssel fehlt. Zuerst start-bridge.sh ausführen.")?
            .parse()?)
    }
    pub(super) fn install(&self, name: &str) -> Result<PathBuf, Error> {
        let path = Self::path()?.with_file_name(name);
        let dir = path.parent().ok_or("Bridge-Verzeichnis fehlt")?;
        fs::create_dir_all(dir)?;
        // Atomic replacement with a new private inode (0600 on Unix) on every start.
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(self.0.as_bytes())?;
        tmp.persist(&path)?;
        Ok(path)
    }
}
pub(super) fn local_addr(raw: &str) -> Result<SocketAddr, Error> {
    // Never let container detection expand the client's allowed destinations.
    listener_addr(raw, false)
}

pub(super) fn listener_addr(raw: &str, devcontainer: bool) -> Result<SocketAddr, Error> {
    let addr: SocketAddr = raw.parse()?;
    if addr.ip().is_loopback() || (devcontainer && addr.ip() == std::net::Ipv4Addr::UNSPECIFIED) {
        return Ok(addr);
    }
    Err("Nur lokale Bridge-Adressen erlaubt".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_forwarding_only_relaxes_the_devcontainer_listener() {
        let wildcard = "0.0.0.0:4720";
        assert!(listener_addr(wildcard, true).is_ok());
        assert!(listener_addr(wildcard, false).is_err());
        assert!(local_addr(wildcard).is_err());
        for container in [true, false] {
            assert!(listener_addr("127.0.0.1:4720", container).is_ok());
            assert!(listener_addr("[::1]:4720", container).is_ok());
            assert!(listener_addr("[::]:4720", container).is_err());
            assert!(listener_addr("192.168.1.1:4720", container).is_err());
        }
    }
}
