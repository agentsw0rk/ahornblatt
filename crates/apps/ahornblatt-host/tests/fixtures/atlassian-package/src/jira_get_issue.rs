// Code body of the tool jira_get_issue (tool ABI v2); helpers are in shared.rs.
let key = match issue_key(&args)? {
    Ok(key) => key,
    Err(message) => return Ok(message),
};
Ok(call("GET", &format!("/rest/api/3/issue/{key}"), &[], None)?.text())
