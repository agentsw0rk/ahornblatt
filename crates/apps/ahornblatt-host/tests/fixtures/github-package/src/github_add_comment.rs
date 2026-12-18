// Code body of the tool github_add_comment (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let number = number(&args, "number")?;
let comment = text(&args, "body")?;
if comment.trim().is_empty() {
    return Err(invalid("body", "empty"));
}
let body = serde_json::json!({ "body": comment });
let created = call("POST", &format!("{repo}/issues/{number}/comments"), &[], Some(body))?.json()?;
Ok(format!("Added a comment to #{number}: {}", created["html_url"].as_str().unwrap_or_default()))
