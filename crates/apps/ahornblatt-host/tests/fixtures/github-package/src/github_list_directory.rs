// Code body of the tool github_list_directory (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let path = match optional_text(&args, "path").trim_matches('/') {
    "" => String::new(),
    value => repo_file("path", value)?,
};
let mut query = Vec::new();
if let Some(reference) = optional_ref(&args, "ref")? {
    query.push(("ref", reference));
}
let url = if path.is_empty() {
    format!("{repo}/contents")
} else {
    format!("{repo}/contents/{}", encode_path(&path))
};
let value = call("GET", &url, &query, None)?.json()?;
let Some(entries) = value.as_array() else {
    return Ok(format!("{path} is a file; use github_read_file"));
};
let lines: Vec<String> = entries
    .iter()
    .map(|entry| {
        let name = entry["name"].as_str().unwrap_or("?");
        match entry["type"].as_str().unwrap_or("?") {
            "dir" => format!("dir  {name}/"),
            kind => format!("{kind:<4} {name} ({} bytes)", entry["size"].as_u64().unwrap_or(0)),
        }
    })
    .collect();
if lines.is_empty() {
    Ok("The directory is empty".to_owned())
} else {
    Ok(lines.join("\n"))
}
