// Code body of the tool github_create_issue (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let title = text(&args, "title")?;
if title.trim().is_empty() {
    return Err(invalid("title", "empty"));
}
let labels: Vec<&str> = args["labels"]
    .as_array()
    .map(|list| list.iter().filter_map(|label| label.as_str()).collect())
    .unwrap_or_default();
let body = serde_json::json!({ "title": title, "body": optional_text(&args, "body"), "labels": labels });
let issue = call("POST", &format!("{repo}/issues"), &[], Some(body))?.json()?;
Ok(format!(
    "Created issue #{}: {}",
    issue["number"],
    issue["html_url"].as_str().unwrap_or_default()
))
