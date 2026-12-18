//! The structured log line of the studio, the identity service and the delegation probe (ADR-0145 D2): one JSON object per line on stderr,
//! `{"ts","level","component","event", …fields}`, secrets masked before it is written. No logging
//! framework: there are only a few call sites.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// Where finished lines go: stderr in a service, a collector in tests.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

/// The sink of the running studio: one line on stderr.
pub fn stderr_sink() -> Sink {
    Arc::new(|line| eprintln!("{line}"))
}

/// The level of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Something went wrong in the studio or behind it (5xx, 424).
    Error,
    /// A refusal worth a look (401, 403, 409).
    Warn,
    /// An ordinary refusal (other 4xx).
    Info,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
        }
    }
}

/// Writes one line to `sink`: the fields after `ts`, `level`, `component` and `event` in the order
/// given; every text is masked ([`mask`]). `oid` and ids may be fields, names and tokens never.
pub fn log_line(sink: &Sink, level: Level, component: &str, event: &str, fields: &[(&str, Value)]) {
    sink(&format_line(&now(), level, component, event, fields));
}

/// The line itself (without writing it), with `ts` given.
pub fn format_line(
    ts: &str,
    level: Level,
    component: &str,
    event: &str,
    fields: &[(&str, Value)],
) -> String {
    let head = [
        ("ts", Value::from(ts)),
        ("level", Value::from(level.name())),
        ("component", Value::from(component)),
        ("event", Value::from(event)),
    ];
    let pairs: Vec<String> = head
        .iter()
        .map(|(key, value)| (*key, value))
        .chain(fields.iter().map(|(key, value)| (*key, value)))
        .map(|(key, value)| {
            let value = match value {
                Value::String(text) => Value::String(mask(text)),
                other => other.clone(),
            };
            format!("{}:{value}", Value::from(key))
        })
        .collect();
    format!("{{{}}}", pairs.join(","))
}

/// Headers whose value (the rest of the line) is never written.
const SECRET_HEADERS: [&str; 6] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "txn-token",
    "x-api-key",
];

/// Token prefixes of the secrets the platform knows (OpenBao, GitHub).
const SECRET_PREFIXES: [&str; 6] = ["hvs.", "hvb.", "ghp_", "gho_", "ghs_", "github_pat_"];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._~+/=-".contains(c)
}

fn looks_secret(word: &str) -> bool {
    (word.starts_with("eyJ") && word.matches('.').count() >= 2)
        || SECRET_PREFIXES
            .iter()
            .any(|prefix| word.starts_with(prefix) && word.len() > prefix.len() + 4)
}

/// `text` with what looks like a secret replaced by `***`: a JWT, a known token prefix, the word after
/// `Bearer` and the value of an `Authorization`, `Cookie` or `Txn-Token` header. A second net behind
/// messages that are clean by construction (ADR-0145 D2).
pub fn mask(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut next_secret, mut header_pending, mut line_secret) = (false, false, false);
    let mut rest = text;
    while !rest.is_empty() {
        let token = rest.starts_with(is_token_char);
        let len = rest
            .find(|c: char| is_token_char(c) != token)
            .unwrap_or(rest.len());
        let (part, tail) = rest.split_at(len);
        rest = tail;
        if token {
            if line_secret || next_secret || looks_secret(part) {
                out.push_str("***");
            } else {
                out.push_str(part);
            }
            next_secret = !line_secret && part.eq_ignore_ascii_case("bearer");
            header_pending = SECRET_HEADERS
                .iter()
                .any(|header| part.eq_ignore_ascii_case(header));
            continue;
        }
        out.push_str(part);
        if line_secret && part.contains(['\n', '"']) {
            line_secret = false;
        }
        if header_pending && part.contains(':') {
            line_secret = true;
        }
        header_pending = header_pending && part.trim().is_empty();
        next_secret = next_secret && part.trim().is_empty();
    }
    out
}

fn now() -> String {
    let text = rfc3339(SystemTime::now());
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_millis());
    format!("{}.{millis:03}Z", &text[..19])
}

/// `time` as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn rfc3339(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    const JWT: &str = "eyJhbGciOiJSUzI1NiJ9.eyJvaWQiOiJhYmMifQ.c2lnbmF0dXJl";

    #[test]
    fn a_line_has_the_fixed_fields_first_then_the_given_ones_in_order() {
        let line = format_line(
            "2026-12-08T14:25:04.123Z",
            Level::Error,
            "studio",
            "api_error",
            &[("status", json!(424)), ("code", json!("agent_refused"))],
        );
        assert_eq!(
            line,
            r#"{"ts":"2026-12-08T14:25:04.123Z","level":"error","component":"studio","event":"api_error","status":424,"code":"agent_refused"}"#
        );
    }

    #[test]
    fn formats_times_as_rfc3339() {
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_795_000_000);
        assert_eq!(rfc3339(time), "2026-11-18T11:06:40Z");
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn every_level_has_its_name() {
        for (level, name) in [
            (Level::Error, "error"),
            (Level::Warn, "warn"),
            (Level::Info, "info"),
        ] {
            let line = format_line("t", level, "studio", "e", &[]);
            let parsed: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(parsed["level"], name);
        }
    }

    #[test]
    fn the_sink_receives_one_line_with_a_millisecond_timestamp() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink: Sink = {
            let seen = seen.clone();
            Arc::new(move |line| seen.lock().unwrap().push(line.to_owned()))
        };
        log_line(&sink, Level::Info, "studio", "x", &[("oid", json!("3f2a"))]);
        let lines = seen.lock().unwrap();
        assert_eq!(lines.len(), 1);
        let parsed: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(parsed["oid"], "3f2a");
        let ts = parsed["ts"].as_str().unwrap();
        assert!(
            ts.len() == 24 && ts.ends_with('Z') && &ts[19..20] == ".",
            "{ts}"
        );
    }

    #[test]
    fn a_jwt_a_bearer_word_and_secret_headers_never_reach_the_line() {
        let message = format!(
            "got {JWT} and Bearer abc.def; Authorization: Basic dXNlcjpwdw== next\nCookie: s=1; t=2\nTxn-Token: {JWT}; token hvs.CAESIabcdefgh"
        );
        let line = format_line("t", Level::Error, "studio", "e", &[("msg", json!(message))]);
        for secret in [JWT, "abc.def", "dXNlcjpwdw==", "s=1", "hvs.CAESI", "eyJ"] {
            assert!(!line.contains(secret), "{secret} in {line}");
        }
        assert!(line.contains("got ***"), "{line}");
        assert!(
            line.contains("Authorization: ***") && line.contains("\\nCookie: ***"),
            "{line}"
        );
    }

    #[test]
    fn an_oid_and_ordinary_text_pass_unchanged() {
        let text = "the agent answered 401 Unauthorized: not allowed (oid 3f2a9c1e-0000-4000-8000-123456789abc)";
        assert_eq!(mask(text), text);
    }
}
