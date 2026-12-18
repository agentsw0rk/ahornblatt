// Code body of the tool github_read_file (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let path = repo_file("path", text(&args, "path")?)?;
let mut query = Vec::new();
if let Some(reference) = optional_ref(&args, "ref")? {
    query.push(("ref", reference));
}
let value = call("GET", &format!("{repo}/contents/{}", encode_path(&path)), &query, None)?.json()?;
if value.is_array() {
    return Err(format!("{path} is a directory; use github_list_directory"));
}
if value["type"] != "file" {
    return Ok(format!("{path} is a {}, not a file", value["type"].as_str().unwrap_or("special entry")));
}
if value["encoding"] != "base64" {
    return Err(format!("{path} is too large for the contents API (over 1 MiB) and cannot be read here"));
}
let bytes = base64_decode(value["content"].as_str().unwrap_or_default())
    .ok_or_else(|| "GitHub sent content that is not base64".to_owned())?;
match String::from_utf8(bytes) {
    Ok(content) => Ok(content),
    Err(error) => Ok(format!("{path} is a binary file ({} bytes), not shown", error.as_bytes().len())),
}
