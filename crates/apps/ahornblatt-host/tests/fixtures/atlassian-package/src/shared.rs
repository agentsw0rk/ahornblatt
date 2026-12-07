// Code shared by all tools of the package: it is put in front of every tool body by the build.
// The host adds the Authorization header (the grant's ${basic:...} template), so no tool sees
// the credentials. The site comes from `config.base_url`.

// Status and body of a response.
struct Reply {
    status: u16,
    body: String,
}

impl Reply {
    fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    // `HTTP <status>\n<body>`, also for errors, so the model sees what went wrong.
    fn text(&self) -> String {
        format!("HTTP {}\n{}", self.status, self.body)
    }
}

// The site as scheme and host (and port) from `config.base_url`; a pasted `.../wiki` URL works.
fn site() -> Result<String, String> {
    let config = config();
    let raw = config["base_url"]
        .as_str()
        .ok_or_else(|| "config.base_url is not set".to_owned())?;
    let invalid = |reason: &str| format!("invalid Atlassian base URL: {reason}");
    let (scheme, rest) = raw.split_once("://").ok_or_else(|| invalid("no scheme"))?;
    if scheme != "https" && scheme != "http" {
        return Err(invalid("the scheme must be https"));
    }
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(invalid("no host"));
    }
    if authority.contains('@') {
        return Err(invalid("no credentials in the URL"));
    }
    Ok(format!("{scheme}://{authority}"))
}

// One request; the result is status and body. `query` values are percent-encoded here.
fn call(
    method: &str,
    path: &str,
    query: &[(&str, String)],
    body: Option<serde_json::Value>,
) -> Result<Reply, String> {
    let base = site()?;
    let mut url = format!("{base}{path}");
    for (index, (name, value)) in query.iter().enumerate() {
        url.push(if index == 0 { '?' } else { '&' });
        url.push_str(&format!("{}={}", url_encode(name), url_encode(value)));
    }
    let mut request = HttpRequest::new(method, &url).header("Accept", "application/json");
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .map_err(|error| format!("request to {base} failed: {error}"))?;
    Ok(Reply {
        status: response.status,
        body: response.body,
    })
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

// A count in 1-50, `default` if missing.
fn limit(args: &serde_json::Value, field: &str, default: i64) -> i64 {
    args[field].as_i64().unwrap_or(default).clamp(1, 50)
}

// The text of a request that fails before it is sent: `Invalid <field>: <value>`.
fn invalid(field: &str, value: &str) -> String {
    format!("Invalid {field}: {value}")
}

// An issue key (`ABC-123`, `[A-Za-z][A-Za-z0-9_]*-[0-9]+`) or an issue ID (digits only).
fn is_issue_key(value: &str) -> bool {
    if is_page_id(value) {
        return true;
    }
    let Some((project, number)) = value.rsplit_once('-') else {
        return false;
    };
    let mut chars = project.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && is_page_id(number)
}

// Digits only, not empty (page IDs).
fn is_page_id(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

// The issue key of `args`, or the text that goes back to the model instead of a request.
fn issue_key<'a>(args: &'a serde_json::Value) -> Result<Result<&'a str, String>, String> {
    let key = text(args, "issue_key")?;
    Ok(if is_issue_key(key) { Ok(key) } else { Err(invalid("issue_key", key)) })
}

// Lines of `text` split at \n, \r\n and \r; a trailing line break yields a last empty line,
// the empty text one empty line.
fn lines(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                result.push(&text[start..index]);
                start = index + 1;
            }
            b'\r' => {
                result.push(&text[start..index]);
                if bytes.get(index + 1) == Some(&b'\n') {
                    index += 1;
                }
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    result.push(&text[start..]);
    result
}

// `text` as an Atlassian Document Format document: one paragraph per line; ADF forbids empty
// text nodes, so blank lines become empty paragraphs.
fn adf_document(text: &str) -> serde_json::Value {
    let paragraphs: Vec<serde_json::Value> = lines(text)
        .into_iter()
        .map(|line| {
            if line.trim().is_empty() {
                serde_json::json!({ "type": "paragraph" })
            } else {
                serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": line }] })
            }
        })
        .collect();
    serde_json::json!({ "type": "doc", "version": 1, "content": paragraphs })
}

// A Confluence storage-format body.
fn storage(value: &str) -> serde_json::Value {
    serde_json::json!({ "representation": "storage", "value": value })
}
