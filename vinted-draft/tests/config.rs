use std::{fs, path::PathBuf};
use vinted_draft::config::{Env, parse_dotenv};

fn empty_tmp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

#[test]
fn parses_dotenv_comments_exports_and_quotes() {
    let parsed = parse_dotenv(
        "# comment line\n\nexport TYPESAFE_API_KEY=\"quoted-key\"\nJEV_API_KEY='single-quoted'\nPLAIN=value\n",
    );
    assert_eq!(
        parsed.get("TYPESAFE_API_KEY").map(String::as_str),
        Some("quoted-key")
    );
    assert_eq!(
        parsed.get("JEV_API_KEY").map(String::as_str),
        Some("single-quoted")
    );
    assert_eq!(parsed.get("PLAIN").map(String::as_str), Some("value"));
}

#[test]
fn loads_dotenv_file_and_reads_first_non_empty_key() {
    let dir = empty_tmp_dir("config-dotenv-");
    let dotenv_path = dir.path().join(".env");
    fs::write(
        &dotenv_path,
        "TYPESAFE_API_KEY=\nJEV_API_KEY='from-dotenv'\n",
    )
    .unwrap();

    let env = Env::from_dotenv_path(&dotenv_path);
    assert_eq!(
        env.first_non_empty(&["VINTED_TEST_UNUSED_PRIMARY", "JEV_API_KEY"]),
        Some("from-dotenv".to_owned())
    );
}
