//! Tool packages (ADR-0107): OCI references, selection and renaming.

use super::Rules;
use super::{ValidationError, ValidationErrorKind, escape_pointer_token, is_snake_case_identifier};
use crate::ToolOrigin;

/// The config of an entry (ADR-0141): an object whose URLs (strings with an http or https scheme)
/// have a host that a grant of the entry allows, so a wrong `base_url` is an error at load time
/// and not a refusal at the first call.
fn check_config(
    base: &str,
    config: &serde_json::Value,
    package: &crate::ToolPackageSpec,
    push: &mut impl FnMut(String, ValidationErrorKind),
) {
    if !config.is_object() {
        push(
            base.to_owned(),
            ValidationErrorKind::ToolPackageConfigNotObject,
        );
        return;
    }
    fn walk(
        path: &str,
        value: &serde_json::Value,
        package: &crate::ToolPackageSpec,
        push: &mut impl FnMut(String, ValidationErrorKind),
    ) {
        match value {
            serde_json::Value::String(text)
                if text.starts_with("https://") || text.starts_with("http://") =>
            {
                let host = crate::origin_host(text).unwrap_or_default();
                let granted = package.network.values().any(|grant| {
                    grant
                        .allowed_hosts
                        .iter()
                        .any(|allowed| crate::host_matches(allowed, &host))
                });
                if !granted {
                    push(
                        path.to_owned(),
                        ValidationErrorKind::ConfigUrlHostNotGranted { host },
                    );
                }
            }
            serde_json::Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    walk(&format!("{path}/{index}"), item, package, push);
                }
            }
            serde_json::Value::Object(map) => {
                for (key, item) in map {
                    walk(
                        &format!("{path}/{}", escape_pointer_token(key)),
                        item,
                        package,
                        push,
                    );
                }
            }
            _ => {}
        }
    }
    walk(base, config, package, push);
}

impl Rules<'_> {
    /// Tool packages (ADR-0107): one source, a valid reference, snake_case names that are
    /// unique among all tools. Fetching is not part of validation, so the ABI version of a
    /// package and the names of unselected tools are checked when it is resolved.
    pub(super) fn check_tool_packages(&self, errors: &mut Vec<ValidationError>) {
        let mut push = |path: String, kind| errors.push(ValidationError { path, kind });
        for (index, package) in self.tool_packages.iter().enumerate() {
            let path = format!("/tool_packages/{index}");
            match (&package.oci, &package.git) {
                (Some(reference), None) => {
                    if let Err(reason) = crate::OciReference::parse(reference) {
                        push(
                            format!("{path}/oci"),
                            ValidationErrorKind::InvalidOciReference { reason },
                        );
                    }
                }
                (None, Some(_)) => {
                    if let Err(problem) = crate::GitSource::from_entry(package) {
                        push(
                            format!("{path}/{}", problem.field),
                            ValidationErrorKind::InvalidGitSource {
                                reason: problem.reason,
                            },
                        );
                    }
                }
                _ => push(path.clone(), ValidationErrorKind::ToolPackageSource),
            }
            if package.git.is_none() {
                for (field, used) in [
                    ("path", package.path.is_some()),
                    ("rev", package.rev.is_some()),
                    ("tag", package.tag.is_some()),
                    ("branch", package.branch.is_some()),
                ] {
                    if used && package.oci.is_some() {
                        push(
                            format!("{path}/{field}"),
                            ValidationErrorKind::InvalidGitSource {
                                reason: format!("`{field}` belongs to `git` sources"),
                            },
                        );
                    }
                }
            }
            for (tool_index, tool) in package.tools.iter().flatten().enumerate() {
                if !is_snake_case_identifier(tool) {
                    push(
                        format!("{path}/tools/{tool_index}"),
                        ValidationErrorKind::InvalidId { id: tool.clone() },
                    );
                }
            }
            for (from, to) in &package.renames {
                let at = format!("{path}/as/{}", escape_pointer_token(from));
                let selected = package
                    .tools
                    .as_ref()
                    .is_none_or(|tools| tools.contains(from));
                if !selected {
                    push(at, ValidationErrorKind::UnknownTool { name: from.clone() });
                } else if !is_snake_case_identifier(to) {
                    push(at, ValidationErrorKind::InvalidId { id: to.clone() });
                }
            }
            if let Some(config) = &package.config {
                check_config(&format!("{path}/config"), config, package, &mut push);
            }
            for (tool, grant) in &package.network {
                let at = format!("{path}/network/{}", escape_pointer_token(tool));
                let selected = package
                    .tools
                    .as_ref()
                    .is_none_or(|tools| tools.contains(tool));
                if !selected {
                    push(
                        at.clone(),
                        ValidationErrorKind::UnknownTool { name: tool.clone() },
                    );
                } else if !is_snake_case_identifier(tool) {
                    push(
                        at.clone(),
                        ValidationErrorKind::InvalidId { id: tool.clone() },
                    );
                }
                let mut grant_errors = Vec::new();
                super::network::check_grant(&at, grant, &mut grant_errors);
                for error in grant_errors {
                    push(error.path, error.kind);
                }
            }
        }
        self.check_tool_collisions(&self.tool_namespace(), &[ToolOrigin::Package], errors);
    }
}
