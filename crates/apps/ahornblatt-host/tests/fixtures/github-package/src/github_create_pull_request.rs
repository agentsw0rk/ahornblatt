// Code body of the tool github_create_pull_request (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let title = text(&args, "title")?;
if title.trim().is_empty() {
    return Err(invalid("title", "empty"));
}
// head is a branch, or owner:branch for a branch of a fork.
let head = text(&args, "head")?;
match head.split_once(':') {
    Some((owner, branch)) => {
        name_part(&serde_json::json!({ "head": owner }), "head")?;
        ref_name("head", branch)?;
    }
    None => {
        ref_name("head", head)?;
    }
}
let base = ref_name("base", text(&args, "base")?)?;
let body = serde_json::json!({
    "title": title,
    "head": head,
    "base": base,
    "body": optional_text(&args, "body"),
    "draft": args["draft"].as_bool().unwrap_or(false),
});
let pull = call("POST", &format!("{repo}/pulls"), &[], Some(body))?.json()?;
Ok(format!(
    "Opened pull request #{}: {}",
    pull["number"],
    pull["html_url"].as_str().unwrap_or_default()
))
