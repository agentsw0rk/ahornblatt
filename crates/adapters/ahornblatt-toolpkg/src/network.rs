//! Network declarations against built modules (ADR-0135 stage 2): a module that imports
//! `ahornblatt::http_request` must have its tool declare `network`; a declaration without the
//! import is only a warning.

use ahornblatt_tools::{PackageTool, imports_http_request};

/// The error for a module that uses the network without declaring it.
pub fn undeclared_import(tool: &PackageTool, module: &[u8]) -> Option<String> {
    (tool.network.is_none() && imports_http_request(module)).then(|| {
        format!(
            "tool '{}' imports ahornblatt::http_request but declares no `network` in \
             ahornblatt-tools.json: add \"network\": {{ \"hosts\": [...] }}",
            tool.name
        )
    })
}

/// The warning for a declaration whose module never calls the network.
pub fn unused_declaration(tool: &PackageTool, module: &[u8]) -> Option<String> {
    (tool.network.is_some() && !imports_http_request(module)).then(|| {
        format!(
            "tool '{}' declares `network` but its module does not import ahornblatt::http_request",
            tool.name
        )
    })
}
