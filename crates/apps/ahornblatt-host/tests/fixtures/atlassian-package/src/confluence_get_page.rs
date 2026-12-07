// Code body of the tool confluence_get_page (tool ABI v2); helpers are in shared.rs.
let id = text(&args, "page_id")?;
if !is_page_id(id) {
    return Ok(invalid("page_id", id));
}
let query = [("body-format", "storage".to_owned())];
Ok(call("GET", &format!("/wiki/api/v2/pages/{id}"), &query, None)?.text())
