//! A tool package folder that is built and checked on its own (ADR-0138 stage 3): the studio's
//! *Build & Test*. Every tool is compiled with the module builder; the result is given per tool
//! with the compiler's messages, so one failing tool does not hide the others.

use std::path::Path;

use ahornblatt_spec::ToolSpec;

use crate::{ModuleBuilder, ToolDiagnostic};

/// How one tool of the package built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolBuild {
    pub name: String,
    /// The size of the module when it built.
    pub module_size: Option<usize>,
    /// The compiler's errors; empty when it built.
    pub errors: Vec<ToolDiagnostic>,
    /// Warnings that do not stop the package (a declaration the module does not use).
    pub warnings: Vec<String>,
}

impl ToolBuild {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Validates the folder (`validate::check_folder`) and builds each tool. `Err` holds the
/// problems that stop everything (manifest, missing code, forbidden constructs, dependencies that
/// cannot be prepared); compile errors are per tool in the `Ok`.
pub fn build_tools(dir: &Path, builder: &dyn ModuleBuilder) -> Result<Vec<ToolBuild>, Vec<String>> {
    let manifest = crate::validate::check_folder(dir)?;
    builder
        .prepare()
        .map_err(|error| vec![format!("tool dependencies not prepared: {error}")])?;
    let shared = std::fs::read_to_string(dir.join(crate::SHARED_FILE)).ok();
    let mut results = Vec::new();
    for tool in &manifest.tools {
        let relative = format!("src/{}.rs", tool.name);
        let code = std::fs::read_to_string(dir.join(&relative))
            .map_err(|error| vec![format!("{relative}: {error}")])?;
        let spec = ToolSpec {
            name: tool.name.clone(),
            description: tool.description.clone(),
            args: tool.args.clone(),
            code,
            network: None,
        };
        results.push(
            match builder.build_diagnosed_shared(&spec, shared.as_deref()) {
                Ok(module) => match crate::network::undeclared_import(tool, &module) {
                    Some(message) => ToolBuild {
                        name: tool.name.clone(),
                        module_size: None,
                        errors: vec![ToolDiagnostic {
                            message,
                            line: None,
                            column: None,
                        }],
                        warnings: Vec::new(),
                    },
                    None => ToolBuild {
                        name: tool.name.clone(),
                        module_size: Some(module.len()),
                        errors: Vec::new(),
                        warnings: crate::network::unused_declaration(tool, &module)
                            .into_iter()
                            .collect(),
                    },
                },
                Err(errors) => ToolBuild {
                    name: tool.name.clone(),
                    module_size: None,
                    errors,
                    warnings: Vec::new(),
                },
            },
        );
    }
    Ok(results)
}
