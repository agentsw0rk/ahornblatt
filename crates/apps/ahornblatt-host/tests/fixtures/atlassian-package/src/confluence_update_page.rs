// Code body of the tool confluence_update_page (tool ABI v2); helpers are in shared.rs.
let id = text(&args, "page_id")?;
if !is_page_id(id) {
    return Ok(invalid("page_id", id));
}
let path = format!("/wiki/api/v2/pages/{id}");
let current = call("GET", &path, &[], None)?;
if !current.is_success() {
    return Ok(current.text());
}
let parsed: Value = serde_json::from_str(&current.body).unwrap_or(Value::Null);
let Some(version) = parsed["version"]["number"].as_i64() else {
    return Err("the page has no version number in the response".to_owned());
};
let page = serde_json::json!({
    "id": id,
    "status": "current",
    "title": text(&args, "title")?,
    "body": storage(text(&args, "body")?),
    "version": { "number": version + 1 },
});
Ok(call("PUT", &path, &[], Some(page))?.text())
