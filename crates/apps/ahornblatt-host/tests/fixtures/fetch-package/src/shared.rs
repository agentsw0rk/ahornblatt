// Code shared by the tools of the package: the HTML to text conversion and the result text.
// The hosts, per-host headers and workload identity come from the spec's network grant; the
// host adds them, so the tool never sees a credential.

// HTML reduced to text: scripts, styles and comments dropped, tags removed (block tags break the
// line), common entities decoded, whitespace collapsed.
fn html_to_text(html: &str) -> String {
    const BLOCK: [&str; 18] = [
        "p", "div", "br", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "table",
        "section", "article", "header", "footer",
    ];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start..];
        if let Some(inner) = tag.strip_prefix("<!--") {
            // A comment is dropped; one that never closes is taken as an ordinary tag below.
            if let Some(end) = inner.find("-->") {
                out.push(' ');
                rest = &inner[end + 3..];
                continue;
            }
        }
        let from = if tag[1..].starts_with('/') { 2 } else { 1 };
        let name_end = tag[from..]
            .find(|c: char| !c.is_ascii_alphanumeric())
            .map_or(tag.len(), |at| at + from);
        let name = tag[from..name_end].to_ascii_lowercase();
        if from == 1 && (name == "script" || name == "style") {
            if let Some(end) = find_closing(tag, &name) {
                out.push(' ');
                rest = &tag[end..];
                continue;
            }
        }
        match tag.find('>') {
            Some(end) => {
                out.push(if BLOCK.contains(&name.as_str()) { '\u{1}' } else { ' ' });
                rest = &tag[end + 1..];
            }
            None => {
                out.push('<');
                rest = &tag[1..];
            }
        }
    }
    out.push_str(rest);
    let text = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    text.split('\u{1}')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

// The byte offset after `</name ...>` in `text` (case-insensitive), if there is one.
fn find_closing(text: &str, name: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let closing = format!("</{name}");
    let at = lower.find(&closing)?;
    let end = lower[at..].find('>')?;
    Some(at + end + 1)
}

// The standard reason phrase of a status code ("" when unknown).
fn reason(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        422 => "Unprocessable Entity",
        423 => "Locked",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

// The value of a response header, ignoring the case of the name.
fn header_of(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

// Status line, a few headers and the body as text.
fn render(response: &HttpResponse) -> String {
    let content_type = header_of(&response.headers, "content-type");
    let content_length = header_of(&response.headers, "content-length");
    let mut text = if response.base64 {
        "[binary body, not shown]".to_owned()
    } else {
        response.body.clone()
    };
    if content_type.as_deref().is_some_and(|kind| kind.to_ascii_lowercase().contains("html")) {
        text = html_to_text(&text);
    }
    let mut out = format!("HTTP {} {}", response.status, reason(response.status)).trim_end().to_owned();
    if let Some(kind) = content_type {
        out.push_str(&format!("\ncontent-type: {kind}"));
    }
    if let Some(length) = content_length {
        out.push_str(&format!("\ncontent-length: {length}"));
    }
    out.push_str("\n\n");
    out.push_str(&text);
    if response.truncated {
        out.push_str("\n[truncated at the response size limit of the grant]");
    }
    out
}
