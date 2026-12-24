use anyhow::{Result, ensure};
use redstage_core::Project;
use std::{env, path::Path};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let action = args.next();
    let project = Project::parse(&std::fs::read_to_string(
        env::var("REDSTAGE_CONFIG").unwrap_or_else(|_| "fixtures/local/redstage.yaml".into()),
    )?)?;
    match action.as_deref() {
        Some("fixture") => {
            redstage_docker::fixture_action(&project, &args.next().unwrap_or_default()).await?
        }
        Some("scan") => {
            let root = args.next().map(Into::into).unwrap_or(project.root_dir);
            let key = root.clone();
            let brain = tokio::task::spawn_blocking(move || redstage_brain::scan(&root)).await??;
            let summary = serde_json::to_string(&brain)?;
            redstage_store::save_brain(Path::new(".redstage").into(), key, summary.clone()).await?;
            println!("{summary}");
        }
        Some("run") => {
            let count = args.next().unwrap_or_else(|| "20".into()).parse()?;
            let summary =
                redstage_swarm::run(&project, count, tokio::sync::broadcast::channel(16).0).await?;
            println!("{}", serde_json::to_string(&summary)?);
            ensure!(summary.errors == 0, "Sessions en échec");
        }
        Some("studio") => redstage_server::serve(project).await?,
        _ => anyhow::bail!("redstage studio | scan [dossier] | run [sessions]"),
    }
    Ok(())
}
