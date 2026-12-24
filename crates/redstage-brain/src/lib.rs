use anyhow::Result;
use graphql_parser::schema::{Definition, TypeDefinition, parse_schema};
use serde::Serialize;
use serde_json::Value;
use std::{fs, path::Path};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GraphqlOp {
    pub kind: String,
    pub name: String,
    pub args: Vec<String>,
    pub return_type: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OpenApiRoute {
    pub method: String,
    pub path: String,
    pub summary: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ComposeService {
    pub file: String,
    pub name: String,
    pub image: String,
    pub ports: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownDoc {
    pub path: String,
    pub title: String,
    pub headings: Vec<String>,
    pub excerpt: String,
}

#[derive(Default, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProjectBrain {
    pub files: Vec<String>,
    pub markdown: usize,
    pub compose: usize,
    pub graphql: usize,
    pub openapi: usize,
    pub invalid: usize,
    pub graphql_ops: Vec<GraphqlOp>,
    pub openapi_routes: Vec<OpenApiRoute>,
    pub compose_services: Vec<ComposeService>,
    pub markdown_docs: Vec<MarkdownDoc>,
}

fn summarize_markdown(path: &str, raw: &str) -> MarkdownDoc {
    let mut title = String::new();
    let mut headings = Vec::new();
    let mut body_lines = Vec::new();

    for line in raw.lines().take(120) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") || trimmed.starts_with("---") {
            continue;
        }
        if let Some(h1) = trimmed.strip_prefix("# ") {
            let safe = redstage_core::redact_inline(h1.trim());
            if title.is_empty() {
                title = safe;
            }
        } else if let Some(h) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("### "))
        {
            if headings.len() < 8 {
                headings.push(redstage_core::redact_inline(h.trim()));
            }
        } else if body_lines.len() < 3 && !trimmed.starts_with('|') && !trimmed.starts_with("![") {
            body_lines.push(redstage_core::redact_inline(trimmed));
        }
    }
    if title.is_empty() {
        title = path.to_string();
    }
    let excerpt = body_lines.join(" ").chars().take(260).collect::<String>();
    MarkdownDoc {
        path: path.to_string(),
        title,
        headings,
        excerpt,
    }
}

pub fn scan(root: &Path) -> Result<ProjectBrain> {
    let mut brain = ProjectBrain::default();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                if !matches!(
                    name.as_str(),
                    "node_modules"
                        | "target"
                        | "dist"
                        | "build"
                        | "vendor"
                        | "coverage"
                        | "agent-team"
                ) {
                    dirs.push(path);
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > 8_000_000 {
                continue;
            }
            let Ok(rel_path) = path.strip_prefix(root) else {
                continue;
            };
            let relative = rel_path.to_string_lossy();
            let safe_name = redstage_core::redact(&relative);
            if name.ends_with(".md") {
                brain.files.push(safe_name.clone());
                brain.markdown += 1;
                if brain.markdown_docs.len() < 40
                    && let Ok(source) = fs::read_to_string(&path)
                {
                    brain
                        .markdown_docs
                        .push(summarize_markdown(&safe_name, &source));
                }
            } else if name.ends_with(".gql") || name.ends_with(".graphql") {
                let Ok(source) = fs::read_to_string(&path) else {
                    brain.invalid += 1;
                    continue;
                };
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
                                for field in obj.fields {
                                    brain.graphql_ops.push(GraphqlOp {
                                        kind: obj.name.clone(),
                                        name: field.name,
                                        args: field
                                            .arguments
                                            .into_iter()
                                            .map(|a| format!("{}: {}", a.name, a.value_type))
                                            .collect(),
                                        return_type: field.field_type.to_string(),
                                    });
                                }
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
                let Ok(source) = fs::read_to_string(&path) else {
                    brain.invalid += 1;
                    continue;
                };
                let Ok(doc) = serde_yaml::from_str::<Value>(&source) else {
                    brain.invalid += 1;
                    continue;
                };
                if let Some(services) = doc["services"].as_object() {
                    brain.compose += 1;
                    for (svc_name, svc) in services {
                        let image = svc["image"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| "build".into());
                        let ports = svc["ports"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|p| p.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        brain.compose_services.push(ComposeService {
                            file: safe_name.clone(),
                            name: svc_name.clone(),
                            image,
                            ports,
                        });
                    }
                }
                if doc["services"].is_object() || doc["paths"].is_object() {
                    brain.files.push(safe_name);
                }
                if let Some(paths) = doc["paths"].as_object() {
                    brain.openapi += paths.len();
                    for (route_path, methods) in paths {
                        if let Some(obj) = methods.as_object() {
                            for (method, spec) in obj {
                                let m = method.to_uppercase();
                                if matches!(
                                    m.as_str(),
                                    "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
                                ) {
                                    let summary = spec["summary"]
                                        .as_str()
                                        .or_else(|| spec["operationId"].as_str())
                                        .unwrap_or_default();
                                    brain.openapi_routes.push(OpenApiRoute {
                                        method: m,
                                        path: route_path.clone(),
                                        summary: redstage_core::redact_inline(summary),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    brain.files.sort();
    brain
        .graphql_ops
        .sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
    brain
        .openapi_routes
        .sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.method.cmp(&b.method)));
    brain.markdown_docs.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(brain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_schema() {
        let b = scan(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/local"
        )))
        .unwrap();
        assert_eq!((b.graphql, b.openapi, b.compose, b.markdown), (1, 2, 1, 1));
        assert_eq!(b.graphql_ops.len(), 1);
        assert_eq!(b.graphql_ops[0].name, "me");
        assert!(!b.openapi_routes.is_empty());
        assert!(!b.compose_services.is_empty());
        assert_eq!(b.markdown_docs.len(), 1);
    }
}
