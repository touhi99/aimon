//! Replaces passwords, tokens and keys before text from an agent is stored or printed.
use regex::{Captures, Regex};
use std::sync::LazyLock;

const HIDDEN: &str = "•••";

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed and valid")
}

static WHOLE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
        r"|\b(?:sk|pk|rk)[-_][A-Za-z0-9_-]{16,}",
        r"|\bgh[pousr]_[A-Za-z0-9]{20,}|\bgithub_pat_\w{20,}|\bglpat-[\w-]{16,}",
        r"|\bxox[a-z]-[\w-]{10,}|\b(?:AKIA|ASIA)[0-9A-Z]{16}\b|\bAIza[\w-]{30,}",
        r"|\bhf_[A-Za-z0-9]{20,}|\bnpm_[A-Za-z0-9]{30,}",
        r"|\beyJ[\w-]{10,}\.[\w-]{10,}(?:\.[\w-]*)?"
    ))
});

static AFTER: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r#"(?i)(\bauthorization\\?["']?\s*[:=]\s*\\?["']?(?:bearer|basic|token)\s+)[\w.~+/=-]+"#,
        r"(?i)(\bbearer\s+)[\w.~+/=-]{20,}",
        r#"(://[^\s/:@'"]*:)[^\s/@'"]+(?:@)"#,
        r#"(?i)([?&](?:key|sig|code|auth|pwd|pass|session|sid|jwt)=)[^&\s"'#]+"#,
        r#"(?i)(\b(?:curl|wget)\b[^\n|;]*?\s(?:-u\s*|--user[ =])["']?[^\s:"']*:)[^\s"']+"#,
        r#"(?i)(\bsshpass\s+-p\s*)(?:"[^"]*"|'[^']*'|\S+)"#,
        r"(?i)(\b(?:password|passphrase|passcode|pin|secret|token|api key)\s+is\s+)\S+",
    ]
    .map(pattern)
    .into()
});

static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)([\w-]*(?:api[_-]?key|token|secret|passw(?:or)?d|passphrase|credential|access[_-]?key",
        r"|private[_-]?key|signature|authorization|cookie)[\w-]*",
        r#"(?:\\?["'])?(?:\s*[=:]\s*|\s+))"#,
        r#"("[^"\n]*"|'[^'\n]*'|\\"[^"\n]*"|[^\s"'&;,)]+)"#
    ))
});

fn is_plain(name: &str, value: &str) -> bool {
    let separated = name.trim_end().ends_with(['=', ':']);
    let is_option = name.trim_start_matches(['"', '\'']).starts_with("--");
    let bare = value.trim_matches(['"', '\'', '\\']);
    let scheme = ["bearer", "basic"].contains(&bare.to_lowercase().as_str());
    let counts_tokens = ["tokens", "tokeniz"]
        .iter()
        .any(|word| name.to_lowercase().contains(word));
    !(separated || is_option)
        || bare.is_empty()
        || bare.starts_with(['$', '<', '•'])
        || scheme
        || counts_tokens
        || is_option && !separated && bare.starts_with('-')
}

pub(crate) fn mask(text: &str) -> String {
    let mut out = WHOLE.replace_all(text, HIDDEN).into_owned();
    for after in AFTER.iter() {
        out = after
            .replace_all(&out, |found: &Captures<'_>| {
                let end = if found[0].ends_with('@') { "@" } else { "" };
                format!("{}{HIDDEN}{end}", &found[1])
            })
            .into_owned();
    }
    NAMED
        .replace_all(&out, |found: &Captures<'_>| {
            if is_plain(&found[1], &found[2]) {
                found[0].to_string()
            } else {
                format!("{}{HIDDEN}", &found[1])
            }
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn hides_credentials_and_keeps_the_rest() {
        for example in [
            "CURL -H 'Authorization: Bearer FAKE' https://a.com/x",
            "CURL -H 'X-Api-Key: FAKE' https://a.com/x",
            "CURL https://me:FAKE@a.com/x",
            "CURL -s -u me:FAKE https://a.com/x",
            "CURL 'https://a.com/x?api_key=FAKE&page=2'",
            "CURL 'https://a.com?token=FAKE'",
            "export DB_PASSWORD=FAKE",
            "export DB_PASSWORD='two FAKE words'",
            "deploy --password FAKE --force",
            r#"{"client_secret": "FAKE"}"#,
            "my password is FAKE",
            "echo ghp_FAKEFAKEFAKEFAKE",
        ] {
            let secret = example.replace("CURL", "curl").replace("FAKE", "hunter2");
            let masked = mask(&secret);
            assert!(!masked.contains("hunter2"), "{secret} became {masked}");
        }
        for plain in [
            "curl https://a.com/reports/2027?page=2&limit=10",
            "git log --author=me --since=yesterday",
            "max_tokens=4000 cargo run",
            r#"{"max_tokens":400}"#,
            "it still looks basic compared to the others",
            "curl -H \"Authorization: Bearer $KEY\" https://a.com",
            "read the token file and explain the secret scan",
        ] {
            assert_eq!(mask(plain), plain);
        }
        assert_eq!(
            mask("curl 'https://a.com/x?api_key=abc&page=2'"),
            "curl 'https://a.com/x?api_key=•••&page=2'"
        );
    }
}
