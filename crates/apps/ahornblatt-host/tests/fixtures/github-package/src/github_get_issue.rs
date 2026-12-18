// Code body of the tool github_get_issue (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let number = number(&args, "number")?;
let issue = call("GET", &format!("{repo}/issues/{number}"), &[], None)?.json()?;
let names = |field: &str, key: &str| -> String {
    issue[field]
        .as_array()
        .map(|list| list.iter().filter_map(|item| item[key].as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
};
let kind = if issue["pull_request"].is_object() { "pull request" } else { "issue" };
let mut out = format!(
    "#{number} {} [{}, {kind}]\nby {}, {} comment(s)",
    issue["title"].as_str().unwrap_or_default(),
    issue["state"].as_str().unwrap_or("?"),
    issue["user"]["login"].as_str().unwrap_or("?"),
    issue["comments"].as_u64().unwrap_or(0)
);
for (label, value) in [("labels", names("labels", "name")), ("assignees", names("assignees", "login"))] {
    if !value.is_empty() {
        out.push_str(&format!("\n{label}: {value}"));
    }
}
out.push_str(&format!("\n{}", issue["html_url"].as_str().unwrap_or_default()));
if let Some(body) = issue["body"].as_str().filter(|body| !body.trim().is_empty()) {
    out.push_str(&format!("\n\n{body}"));
}
Ok(out)
