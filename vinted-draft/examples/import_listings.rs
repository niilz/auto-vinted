//! One-off read-only Firefox import. The generated extension and archives stay under tmp/.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tiny_http::{Method, Response, Server};

type Error = Box<dyn std::error::Error + Send + Sync>;
const MAX_ARTICLES: usize = 12;
const MAX_BYTES: usize = 8 * 1024 * 1024;

fn numeric(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}
fn parse_member(url: &str) -> Result<&str, Error> {
    url.trim()
        .trim_end_matches('/')
        .strip_prefix("https://www.vinted.de/member/")
        .filter(|id| numeric(id))
        .ok_or_else(|| "Profiladresse in tmp/import/profile.url prüfen".into())
}
fn private_dir(dir: &Path) -> Result<(), Error> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err("Kein lokales Importverzeichnis".into());
    }
    Ok(())
}
// Do not expose a partial document to a later run or overwrite an archived article.
fn write_private(file: &Path, bytes: &[u8], replace: bool) -> Result<(), Error> {
    let mut out = tempfile::NamedTempFile::new_in(file.parent().ok_or("Zielverzeichnis fehlt")?)?;
    out.write_all(bytes)?;
    if replace {
        out.persist(file)?;
    } else {
        out.persist_noclobber(file)?;
    }
    Ok(())
}
struct Import<'a> {
    dir: &'a Path,
    member: &'a str,
    remaining: Option<Vec<String>>,
}
impl<'a> Import<'a> {
    fn new(dir: &'a Path, member: &'a str) -> Self {
        Self {
            dir,
            member,
            remaining: None,
        }
    }
    fn accept(&mut self, page: &Value) -> Result<Value, Error> {
        if page["member"] != self.member {
            return Err("Fremdes Profil oder Verkäufer nicht bestätigt".into());
        }
        if let Some(remaining) = &mut self.remaining {
            let id = remaining.last().ok_or("Import bereits abgeschlossen")?;
            if page["item"].as_str() != Some(id.as_str()) {
                return Err("Unerwarteter Artikel".into());
            }
            let html = page["html"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= MAX_BYTES)
                .ok_or("Fehlende oder zu große Artikelseite")?;
            let target = self.dir.join(id);
            private_dir(&target)?;
            write_private(&target.join("article.html"), html.as_bytes(), false)?;
            remaining.pop();
            eprintln!("Artikelseite archiviert. Noch offen: {}", remaining.len());
        } else {
            let mut ids = Vec::new();
            for raw in page["items"].as_array().ok_or("Artikelliste fehlt")? {
                let id = raw
                    .as_str()
                    .filter(|id| numeric(id))
                    .ok_or("Ungültige Artikelkennung")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if ids.is_empty() || ids.len() > MAX_ARTICLES {
                return Err("Unerwartete Anzahl von Artikeln. Bitte Profil prüfen.".into());
            }
            let index = self.dir.join("index.json");
            if index.try_exists()?
                && serde_json::from_slice::<Value>(&fs::read(&index)?)?["member"] != self.member
            {
                return Err("Archiv gehört einem anderen Profil".into());
            }
            let data = json!({"member":self.member,"items":ids});
            write_private(&index, &serde_json::to_vec_pretty(&data)?, true)?;
            let mut remaining = Vec::new();
            for id in ids.iter().rev() {
                if !self.dir.join(id).join("article.html").try_exists()? {
                    remaining.push(id.to_string());
                }
            }
            eprintln!(
                "Profil: {} Inserate sichtbar, {} neu.",
                ids.len(),
                remaining.len()
            );
            self.remaining = Some(remaining);
        }
        Ok(json!({"next":self.remaining.as_ref().and_then(|r|r.last())}))
    }
}

fn main() -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp/import");
    private_dir(&root)?;
    let profile = fs::read_to_string(root.join("profile.url"))?;
    let member = parse_member(&profile)?;
    let server = Server::http(vinted_draft::bridge::default_listener_addr())
        .map_err(|_| "Port 4720 belegt. Import nicht parallel zur Entwurfs-Bridge starten.")?;
    // A short-lived extension gets a separate random capability, not the draft token.
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Zufallsquelle fehlt")?;
    let key = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let addon = root.join("addon");
    private_dir(&addon)?;
    for (name, content) in [
        (
            "manifest.json",
            include_str!("../../firefox-import/manifest.json"),
        ),
        (
            "background.js",
            include_str!("../../firefox-import/background.js"),
        ),
        ("read.js", include_str!("../../firefox-import/read.js")),
    ] {
        write_private(&addon.join(name), content.as_bytes(), true)?;
    }
    let config = addon.join("config.js");
    write_private(
        &config,
        format!("const config={};", json!({"member":member,"key":key})).as_bytes(),
        true,
    )?;
    eprintln!(
        "Bereit: tmp/import/addon/manifest.json in Firefox als temporäres Add-on laden. Zeitfenster: 30 Minuten."
    );
    let result = serve(&server, &key, Import::new(&root, member));
    fs::remove_file(config)?;
    result
}

fn serve(server: &Server, key: &str, mut import: Import<'_>) -> Result<(), Error> {
    let deadline = Instant::now() + Duration::from_secs(1800);
    while Instant::now() < deadline {
        let Some(mut req) = server.recv_timeout(Duration::from_secs(2))? else {
            continue;
        };
        let allowed = req.method() == &Method::Post
            && req.url() == "/import"
            && req.headers().iter().any(|h| {
                h.field.equiv("X-Import-Key")
                    && bool::from(key.as_bytes().ct_eq(h.value.as_bytes()))
            })
            && req
                .headers()
                .iter()
                .filter(|h| h.field.equiv("Origin"))
                .all(|h| h.value.as_str().starts_with("moz-extension://"));
        if !allowed {
            let _ = req.respond(Response::empty(403));
            continue;
        }
        if !req.body_length().is_some_and(|n| n > 0 && n <= MAX_BYTES) {
            let _ = req.respond(Response::empty(413));
            continue;
        }
        let page: Value = serde_json::from_reader(req.as_reader())?;
        if page.get("stop").is_some() {
            let reason = match page["stop"].as_str() {
                Some("warning") => "Vinted-Warnung",
                Some("ambiguous-seller") => "Verkäufer nicht eindeutig",
                Some("missing-content") => "Keine eindeutigen Artikeldaten",
                Some("navigation") => "Unerwartete Navigation",
                _ => "Browser meldet Abbruch",
            };
            let _ = req.respond(Response::empty(200));
            return Err(reason.into());
        }
        let reply = match import.accept(&page) {
            Ok(next) => next,
            Err(e) => {
                let _ = req.respond(Response::empty(409));
                return Err(e);
            }
        };
        req.respond(Response::from_string(reply.to_string()))?;
        if reply["next"].is_null() {
            eprintln!("Alle erkannten Inserate archiviert.");
            return Ok(());
        }
    }
    Err("Import-Zeitfenster beendet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_is_strictly_local_configuration() {
        assert_eq!(
            parse_member("https://www.vinted.de/member/42\n").unwrap(),
            "42"
        );
        for url in [
            "https://example.com/member/42",
            "https://www.vinted.de/member/../42",
            "https://www.vinted.de/member/42?token=abc",
            "https://www.vinted.de/member/",
        ] {
            assert!(parse_member(url).is_err());
        }
    }
    #[test]
    fn only_a_listed_article_of_this_member_is_stored_once() {
        let tmp = tempfile::tempdir_in("../tmp").unwrap();
        let mut import = Import::new(tmp.path(), "42");
        assert!(
            import
                .accept(&json!({"member":"43","items":["1"]}))
                .is_err()
        );
        assert!(
            import
                .accept(&json!({"member":"42","items":["../secret"]}))
                .is_err()
        );
        assert_eq!(
            import
                .accept(&json!({"member":"42","items":["101","101","102"]}))
                .unwrap(),
            json!({"next":"101"})
        );
        for (seller, item) in [("43", "101"), ("42", "102"), ("42", "../bad")] {
            assert!(
                import
                    .accept(&json!({"member":seller,"item":item,"html":"<main>Wrong</main>"}))
                    .is_err()
            );
        }
        assert!(!tmp.path().join("101").exists());
        let article = json!({"member":"42","item":"101","html":"<main>Shirt</main>"});
        assert_eq!(import.accept(&article).unwrap(), json!({"next":"102"}));
        assert!(import.accept(&article).is_err());
        let mut resumed = Import::new(tmp.path(), "42");
        assert_eq!(
            resumed
                .accept(&json!({"member":"42","items":["101","102"]}))
                .unwrap(),
            json!({"next":"102"})
        );
        assert_eq!(
            resumed
                .accept(&json!({"member":"42","item":"102","html":"<main>Top</main>"}))
                .unwrap(),
            json!({"next":null})
        );
        assert_eq!(
            fs::read_to_string(tmp.path().join("101/article.html")).unwrap(),
            "<main>Shirt</main>"
        );
    }
}
