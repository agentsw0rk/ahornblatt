// Code shared by all tools of the package: it is put in front of every tool body by the build.
// The host adds the Authorization, Accept and API version headers (the grant's header templates), so
// no tool sees the token. The API comes from config.base_url (default https://api.github.com).

// A commit sends at most 32 requests per call (tool limit): get ref, get commit, create tree, create
// commit and update ref are 5, every binary file is one blob request more.
const REQUEST_LIMIT: usize = 32;
const BINARY_LIMIT: usize = REQUEST_LIMIT - 5;
// One request body may hold 2 MiB of JSON.
const BODY_LIMIT: usize = 2 * 1024 * 1024;

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_str(&self.body).map_err(|_| "GitHub sent an answer that is not JSON".to_owned())
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

// The API root from config.base_url (scheme, host and a path such as /api/v3 of GitHub Enterprise).
fn api_base() -> Result<String, String> {
    let config = config();
    let raw = config["base_url"].as_str().unwrap_or("https://api.github.com");
    let invalid = |reason: &str| format!("invalid GitHub base URL: {reason}");
    let (scheme, rest) = raw.split_once("://").ok_or_else(|| invalid("no scheme"))?;
    if scheme != "https" && scheme != "http" {
        return Err(invalid("the scheme must be https"));
    }
    let rest = rest.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(invalid("no host"));
    }
    if authority.contains('@') {
        return Err(invalid("no credentials in the URL"));
    }
    Ok(format!("{scheme}://{rest}"))
}

// One request. A status outside 2xx, a truncated answer and a refusal of the host are errors whose
// text goes to the model. query values are percent-encoded here.
fn call(
    method: &str,
    path: &str,
    query: &[(&str, String)],
    body: Option<serde_json::Value>,
) -> Result<Reply, String> {
    let base = api_base()?;
    let mut url = format!("{base}{path}");
    for (index, (name, value)) in query.iter().enumerate() {
        url.push(if index == 0 { '?' } else { '&' });
        url.push_str(&format!("{}={}", url_encode(name), url_encode(value)));
    }
    let mut request = HttpRequest::new(method, &url).header("Accept", "application/vnd.github+json");
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .map_err(|error| format!("request to {base} failed: {error}"))?;
    if response.truncated {
        return Err(format!(
            "{method} {path}: the answer is larger than max_response_bytes of the grant; raise it in the spec's network grant"
        ));
    }
    let reply = Reply {
        status: response.status,
        headers: response.headers,
        body: response.body,
    };
    if (200..300).contains(&reply.status) {
        Ok(reply)
    } else {
        Err(error_text(&reply, method, path))
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    }
}

// GitHub's status and message, plus a hint for a bad token, a missing permission and the rate limit.
fn error_text(reply: &Reply, method: &str, path: &str) -> String {
    let message = reply
        .json()
        .ok()
        .and_then(|value| value["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| reply.body.chars().take(200).collect());
    let mut text = format!("GitHub answered {} {} for {method} {path}: {message}", reply.status, reason(reply.status))
        .replace(" : ", ": ");
    let limited = reply.header("x-ratelimit-remaining") == Some("0")
        || reply.status == 429
        || message.to_ascii_lowercase().contains("rate limit");
    if limited && (reply.status == 403 || reply.status == 429) {
        text.push_str(" The rate limit is reached.");
        if let Some(reset) = reply.header("x-ratelimit-reset").and_then(|value| value.parse::<i64>().ok()) {
            text.push_str(&format!(" It resets at {}.", utc(reset)));
        } else if let Some(seconds) = reply.header("retry-after") {
            text.push_str(&format!(" Retry after {seconds} seconds."));
        }
    } else if reply.status == 401 {
        text.push_str(" Check that GITHUB_TOKEN is set and valid.");
    } else if reply.status == 403 {
        text.push_str(" The token may lack the permission this tool needs.");
    } else if reply.status == 404 {
        text.push_str(" (GitHub also answers 404 when the token cannot see a private repository.)");
    }
    text
}

// A Unix time as UTC text (civil date from days, no date library in the sandbox).
fn utc(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let secs = epoch.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

// Standard base64 (as GitHub sends file contents, with line breaks); None if it is not base64.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0;
    let mut padding = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        if padding > 0 {
            return None;
        }
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (padding <= 2).then_some(out)
}

// A required text argument.
fn text<'a>(args: &'a serde_json::Value, field: &str) -> Result<&'a str, String> {
    args[field]
        .as_str()
        .ok_or_else(|| format!("missing field '{field}' (text)"))
}

// A text argument that may be missing.
fn optional_text<'a>(args: &'a serde_json::Value, field: &str) -> &'a str {
    args[field].as_str().unwrap_or_default()
}

// A positive whole number argument (issue and pull request numbers).
fn number(args: &serde_json::Value, field: &str) -> Result<u64, String> {
    args[field]
        .as_u64()
        .filter(|value| *value > 0)
        .ok_or_else(|| format!("missing field '{field}' (positive integer)"))
}

// The text of a request that fails before it is sent: Invalid <field>: <value>.
fn invalid(field: &str, value: &str) -> String {
    format!("Invalid {field}: {value}")
}

// Owner or repository name: letters, digits, dot, dash and underscore.
fn name_part<'a>(args: &'a serde_json::Value, field: &str) -> Result<&'a str, String> {
    let value = text(args, field)?;
    let ok = !value.is_empty()
        && value.len() <= 100
        && value != "."
        && value != ".."
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    if ok { Ok(value) } else { Err(invalid(field, value)) }
}

// The API path of the repository: /repos/<owner>/<repo>.
fn repo_path(args: &serde_json::Value) -> Result<String, String> {
    Ok(format!("/repos/{}/{}", name_part(args, "owner")?, name_part(args, "repo")?))
}

// A branch, tag or commit name: plain characters only, nothing git would read as a range or option.
fn ref_name<'a>(field: &str, value: &'a str) -> Result<&'a str, String> {
    let ok = !value.is_empty()
        && value.len() <= 200
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._/-".contains(&byte))
        && !value.contains("..")
        && !value.contains("//")
        && !value.starts_with(['/', '.', '-'])
        && !value.ends_with(['/', '.'])
        && !value.ends_with(".lock");
    if ok { Ok(value) } else { Err(invalid(field, value)) }
}

// The ref argument that may be missing (default branch).
fn optional_ref(args: &serde_json::Value, field: &str) -> Result<Option<String>, String> {
    match args[field].as_str() {
        None | Some("") => Ok(None),
        Some(value) => Ok(Some(ref_name(field, value)?.to_owned())),
    }
}

// A path in the repository without a leading or trailing slash; no empty, . or .. segment, no
// backslash and no .git segment. The empty path (repository root) is only for listings.
fn repo_file(field: &str, value: &str) -> Result<String, String> {
    let path = value.trim_matches('/');
    let ok = !path.is_empty()
        && path.len() <= 1000
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && !part.eq_ignore_ascii_case(".git"));
    if ok { Ok(path.to_owned()) } else { Err(invalid(field, value)) }
}

// Percent-encodes every segment of a path, the slashes stay.
fn encode_path(path: &str) -> String {
    path.split('/').map(url_encode).collect::<Vec<_>>().join("/")
}

// The first seven characters of a commit ID.
fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}
