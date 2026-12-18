// Code body of the tool fetch (tool ABI v2); helpers are in shared.rs.
let url = args["url"]
    .as_str()
    .ok_or_else(|| "missing field 'url' (text)".to_owned())?;
let method = args["method"].as_str().unwrap_or("GET").to_ascii_uppercase();
if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].contains(&method.as_str()) {
    return Err("'method' is not an HTTP method the grant can allow (GET, POST, PUT, PATCH, DELETE, HEAD)".to_owned());
}
let mut request = HttpRequest::new(&method, url);
if let Some(map) = args["headers"].as_object() {
    for (name, value) in map {
        let value = value
            .as_str()
            .ok_or_else(|| "'headers' must map names to text".to_owned())?;
        request = request.header(name, value);
    }
}
if let Some(body) = args["body"].as_str() {
    request = request.body(body);
}
let response = request.send()?;
Ok(render(&response))
