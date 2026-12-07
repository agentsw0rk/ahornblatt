// Code body of the tool jira_transition_issue (tool ABI v2); helpers are in shared.rs.
let key = match issue_key(&args)? {
    Ok(key) => key,
    Err(message) => return Ok(message),
};
let wanted = text(&args, "status_name")?;
let path = format!("/rest/api/3/issue/{key}/transitions");
let response = call("GET", &path, &[], None)?;
if !response.is_success() {
    return Ok(response.text());
}
let parsed: Value = serde_json::from_str(&response.body).unwrap_or(Value::Null);
let transitions = parsed["transitions"].as_array().cloned().unwrap_or_default();
let name_of = |value: &Value| value.as_str().unwrap_or_default().to_owned();
let same = |name: &Value| name_of(name).to_lowercase() == wanted.to_lowercase();
let Some(chosen) = transitions
    .iter()
    .find(|t| same(&t["name"]) || same(&t["to"]["name"]))
else {
    let available: Vec<String> = transitions.iter().map(|t| name_of(&t["name"])).collect();
    return Ok(format!("No transition to '{wanted}'. Available: {}", available.join(", ")));
};
let body = serde_json::json!({ "transition": { "id": name_of(&chosen["id"]) } });
Ok(call("POST", &path, &[], Some(body))?.text())
