use anyhow::Result;
use graphql_parser::schema::{Definition, TypeDefinition, parse_schema};
use serde::Serialize;
use serde_json::Value;
use std::{fs, path::Path};

#[derive(Default, Serialize)]
pub struct ProjectBrain {
    pub files: Vec<String>,
    pub markdown: usize,
    pub compose: usize,
    pub graphql: usize,
    pub openapi: usize,
    pub invalid: usize,
}
pub fn scan(root: &Path) -> Result<ProjectBrain> {
    let mut brain = ProjectBrain::default();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                if !matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | "vendor" | "coverage"
                ) {
                    dirs.push(path);
                }
                continue;
            }
            if !kind.is_file() || entry.metadata()?.len() > 8_000_000 {
                continue;
            }
            let relative = path.strip_prefix(root)?.to_string_lossy();
            let safe_name = redstage_core::redact(&relative);
            if name.ends_with(".md") {
                brain.files.push(safe_name);
                brain.markdown += 1;
            } else if name.ends_with(".gql") || name.ends_with(".graphql") {
                let source = fs::read_to_string(path)?;
                match parse_schema::<String>(&source) {
                    Ok(schema) => {
                        brain.files.push(safe_name);
                        for def in schema.definitions {
                            if let Definition::TypeDefinition(TypeDefinition::Object(obj)) = def
                                && matches!(
                                    obj.name.as_str(),
                                    "Query" | "Mutation" | "Subscription"
                                )
                            {
                                brain.graphql += obj.fields.len();
                            }
                        }
                    }
                    Err(_) => brain.invalid += 1,
                }
            } else if (name.contains("compose")
                || name.contains("openapi")
                || name.contains("swagger"))
                && ["yaml", "yml", "json"].contains(
                    &path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default(),
                )
            {
                let source = fs::read_to_string(path)?;
                let Ok(doc) = serde_yaml::from_str::<Value>(&source) else {
                    brain.invalid += 1;
                    continue;
                };
                if doc["services"].is_object() {
                    brain.compose += 1;
                }
                if doc["services"].is_object() || doc["paths"].is_object() {
                    brain.files.push(safe_name);
                }
                if let Some(paths) = doc["paths"].as_object() {
                    brain.openapi += paths.len();
                }
            }
        }
    }
    brain.files.sort();
    Ok(brain)
}
#[test]
fn local_schema() {
    let b = scan(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/local"
    )))
    .unwrap();
    assert_eq!((b.graphql, b.openapi, b.compose, b.markdown), (1, 2, 1, 1));
}
