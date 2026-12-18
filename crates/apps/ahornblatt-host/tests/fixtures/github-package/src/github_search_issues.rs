// Code body of the tool github_search_issues (tool ABI v2); helpers are in shared.rs.
let query = text(&args, "q")?;
if query.trim().is_empty() {
    return Err(invalid("q", "empty"));
}
let limit = args["max_results"].as_i64().unwrap_or(10).clamp(1, 30);
let found = call(
    "GET",
    "/search/issues",
    &[("q", query.to_owned()), ("per_page", limit.to_string())],
    None,
)?
.json()?;
let items = found["items"].as_array().cloned().unwrap_or_default();
if items.is_empty() {
    return Ok("No issues or pull requests found".to_owned());
}
let mut lines = vec![format!("{} found, showing {}", found["total_count"], items.len())];
for item in &items {
    let repository = item["repository_url"]
        .as_str()
        .and_then(|url| url.split_once("/repos/"))
        .map_or("", |(_, name)| name);
    lines.push(format!(
        "{repository}#{} [{}] {} - {}",
        item["number"],
        item["state"].as_str().unwrap_or("?"),
        item["title"].as_str().unwrap_or_default(),
        item["html_url"].as_str().unwrap_or_default()
    ));
}
Ok(lines.join("\n"))
