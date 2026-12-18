// Code body of the tool github_create_branch (tool ABI v2); helpers are in shared.rs.
let repo = repo_path(&args)?;
let branch = ref_name("branch", text(&args, "branch")?)?;
let base = ref_name("base", text(&args, "base")?)?;
let found = call("GET", &format!("{repo}/git/ref/heads/{}", encode_path(base)), &[], None)?.json()?;
let sha = found["object"]["sha"]
    .as_str()
    .ok_or_else(|| format!("GitHub sent no commit for the branch {base}"))?;
let body = serde_json::json!({ "ref": format!("refs/heads/{branch}"), "sha": sha });
call("POST", &format!("{repo}/git/refs"), &[], Some(body))?;
Ok(format!("Created branch {branch} from {base} at {}", short(sha)))
