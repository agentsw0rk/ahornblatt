// Code body of the tool jira_search_issues (tool ABI v2); helpers are in shared.rs.
let jql = text(&args, "jql")?;
let query = [
    ("jql", jql.to_owned()),
    ("maxResults", limit(&args, "max_results", 10).to_string()),
    ("fields", "summary,status,assignee".to_owned()),
];
Ok(call("GET", "/rest/api/3/search/jql", &query, None)?.text())
