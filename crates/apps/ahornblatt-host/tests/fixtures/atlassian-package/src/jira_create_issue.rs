// Code body of the tool jira_create_issue (tool ABI v2); helpers are in shared.rs.
let body = serde_json::json!({ "fields": {
    "project": { "key": text(&args, "project_key")? },
    "issuetype": { "name": text(&args, "issue_type")? },
    "summary": text(&args, "summary")?,
    "description": adf_document(text(&args, "description")?),
} });
Ok(call("POST", "/rest/api/3/issue", &[], Some(body))?.text())
