// Code body of the tool jira_add_comment (tool ABI v2); helpers are in shared.rs.
let key = match issue_key(&args)? {
    Ok(key) => key,
    Err(message) => return Ok(message),
};
let body = serde_json::json!({ "body": adf_document(text(&args, "comment")?) });
Ok(call("POST", &format!("/rest/api/3/issue/{key}/comment"), &[], Some(body))?.text())
