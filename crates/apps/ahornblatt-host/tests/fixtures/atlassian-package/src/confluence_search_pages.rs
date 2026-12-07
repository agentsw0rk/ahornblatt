// Code body of the tool confluence_search_pages (tool ABI v2); helpers are in shared.rs.
let cql = text(&args, "cql")?;
let query = [
    ("cql", cql.to_owned()),
    ("limit", limit(&args, "limit", 10).to_string()),
];
Ok(call("GET", "/wiki/rest/api/search", &query, None)?.text())
