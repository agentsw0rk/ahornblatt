// Code body of the tool github_commit_files (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let branch = ref_name("branch", text(&args, "branch")?)?;
let message = text(&args, "message")?;
if message.trim().is_empty() {
    return Err(invalid("message", "empty"));
}
let files = args["files"]
    .as_array()
    .filter(|files| !files.is_empty())
    .ok_or_else(|| "missing field 'files' (a list with at least one file)".to_owned())?;

// Everything is checked before the first request, so a refused commit changes nothing.
let mut entries = Vec::new();
let mut binary: Vec<(usize, String)> = Vec::new();
let mut seen: Vec<String> = Vec::new();
for file in files {
    let path = repo_file("path", file["path"].as_str().unwrap_or_default())?;
    if seen.contains(&path) {
        return Err(format!("The path {path} is listed twice; a commit holds one change per path."));
    }
    seen.push(path.clone());
    if file["delete"].as_bool().unwrap_or(false) {
        entries.push(serde_json::json!({ "path": path, "mode": "100644", "type": "blob", "sha": null }));
        continue;
    }
    let content = file["content"]
        .as_str()
        .ok_or_else(|| format!("File {path}: 'content' is missing (or set delete to true)"))?;
    match file["encoding"].as_str().unwrap_or("utf-8") {
        "utf-8" => entries.push(serde_json::json!({ "path": path, "mode": "100644", "type": "blob", "content": content })),
        "base64" => {
            if base64_decode(content).is_none() {
                return Err(format!("File {path}: the content is not base64"));
            }
            if content.len() + 1024 > BODY_LIMIT {
                return Err(format!("File {path} is larger than the request limit of 2 MiB; a commit cannot carry it."));
            }
            binary.push((entries.len(), content.to_owned()));
            entries.push(serde_json::json!({ "path": path, "mode": "100644", "type": "blob" }));
        }
        other => return Err(invalid("encoding", other)),
    }
}
if binary.len() > BINARY_LIMIT {
    return Err(format!(
        "Too many binary files: {} (at most {BINARY_LIMIT} per commit; a call may send {REQUEST_LIMIT} requests, the commit itself needs 5 and each binary file one more). Split it into several commits.",
        binary.len()
    ));
}
let tree_size = serde_json::to_string(&entries).map_or(0, |text| text.len());
if tree_size + 1024 > BODY_LIMIT {
    return Err("The files together are larger than the request limit of 2 MiB; split them into several commits.".to_owned());
}

let reference = format!("{repo}/git/refs/heads/{}", encode_path(branch));
let found = call("GET", &format!("{repo}/git/ref/heads/{}", encode_path(branch)), &[], None)?.json()?;
let head = found["object"]["sha"]
    .as_str()
    .ok_or_else(|| format!("GitHub sent no commit for the branch {branch}"))?
    .to_owned();
let parent = call("GET", &format!("{repo}/git/commits/{head}"), &[], None)?.json()?;
let base_tree = parent["tree"]["sha"]
    .as_str()
    .ok_or_else(|| "GitHub sent no tree for the commit".to_owned())?
    .to_owned();
for (index, content) in &binary {
    let body = serde_json::json!({ "content": content, "encoding": "base64" });
    let blob = call("POST", &format!("{repo}/git/blobs"), &[], Some(body))?.json()?;
    let sha = blob["sha"].as_str().ok_or_else(|| "GitHub sent no blob ID".to_owned())?;
    entries[*index]["sha"] = serde_json::json!(sha);
}
let body = serde_json::json!({ "base_tree": base_tree, "tree": entries });
let tree = call("POST", &format!("{repo}/git/trees"), &[], Some(body))?.json()?;
let tree_sha = tree["sha"].as_str().ok_or_else(|| "GitHub sent no tree ID".to_owned())?;
let body = serde_json::json!({ "message": message, "tree": tree_sha, "parents": [head] });
let commit = call("POST", &format!("{repo}/git/commits"), &[], Some(body))?.json()?;
let commit_sha = commit["sha"].as_str().ok_or_else(|| "GitHub sent no commit ID".to_owned())?;
call("PATCH", &reference, &[], Some(serde_json::json!({ "sha": commit_sha, "force": false })))?;
Ok(format!(
    "Committed {} file(s) to {branch}: {} {}",
    files.len(),
    short(commit_sha),
    commit["html_url"].as_str().unwrap_or_default()
)
.trim_end()
.to_owned())
