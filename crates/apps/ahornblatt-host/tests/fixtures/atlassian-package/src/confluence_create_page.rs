// Code body of the tool confluence_create_page (tool ABI v2); helpers are in shared.rs.
let space_key = text(&args, "space_key")?;
let spaces = call("GET", "/wiki/api/v2/spaces", &[("keys", space_key.to_owned())], None)?;
if !spaces.is_success() {
    return Ok(spaces.text());
}
let parsed: Value = serde_json::from_str(&spaces.body).unwrap_or(Value::Null);
let Some(space_id) = parsed["results"][0]["id"].as_str() else {
    return Ok(format!("Space '{space_key}' not found"));
};
let mut page = serde_json::json!({
    "spaceId": space_id,
    "status": "current",
    "title": text(&args, "title")?,
    "body": storage(text(&args, "body")?),
});
let parent = optional_text(&args, "parent_id");
if !parent.trim().is_empty() {
    page["parentId"] = serde_json::json!(parent);
}
Ok(call("POST", "/wiki/api/v2/pages", &[], Some(page))?.text())
