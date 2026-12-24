use anyhow::{Result, ensure};
use redstage_core::Project;
use redstage_swarm::PipelineSpec;
use std::{env, path::Path};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args().skip(1).collect::<Vec<_>>().into_iter();
    let action = args.next();
    if action.as_deref() == Some("pentest")
        || (action.as_deref() == Some("run") && args.clone().any(|arg| arg == "--ci"))
    {
        let mut threshold = "high".to_string();
        let mut format = "json".to_string();
        let mut input = "fixtures/local/observations.json".to_string();
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--ci" => continue,
                "--fail-on" => threshold = args.next().unwrap_or_default(),
                "--format" => format = args.next().unwrap_or_default(),
                "--input" => input = args.next().unwrap_or_default(),
                _ => anyhow::bail!("Option inconnue"),
            }
        }
        let report = redstage_pentest::audit(&std::fs::read_to_string(input)?, &threshold)?;
        println!("{}", redstage_pentest::render(&report, &format)?);
        ensure!(!report.blocked, "Seuil CI atteint");
        return Ok(());
    }
    if action.as_deref() == Some("pipeline") {
        let file = args
            .next()
            .ok_or_else(|| anyhow::anyhow!("Indiquer le fichier YAML/JSON du pipeline"))?;
        let raw = std::fs::read_to_string(&file)?;
        let spec: PipelineSpec = if file.ends_with(".json") {
            serde_json::from_str(&raw)?
        } else {
            serde_yaml::from_str(&raw)?
        };
        let (tx, mut rx) = tokio::sync::broadcast::channel(128);
        let printer = tokio::spawn(async move {
            while let Ok(line) = rx.recv().await {
                eprintln!("{line}");
            }
        });
        let report = redstage_swarm::execute_pipeline(&spec, tx).await?;
        printer.abort();
        println!("{}", serde_json::to_string_pretty(&report)?);
        ensure!(report.ok, "Pipeline en échec");
        return Ok(());
    }
    if action.as_deref() == Some("docker") {
        let sub = args.next().unwrap_or_else(|| "list".into());
        match sub.as_str() {
            "list" => {
                let stacks = redstage_docker::discover_stacks().await?;
                println!("{}", serde_json::to_string_pretty(&stacks)?);
            }
            "start" | "restart" | "snapshot" | "restore" | "purge" => {
                let stack = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Indiquer le nom de la stack Docker"))?;
                let msg = redstage_docker::stack_action(&stack, &sub, None).await?;
                println!("{msg}");
            }
            _ => {
                anyhow::bail!("redstage docker list | start|restart|snapshot|restore|purge <stack>")
            }
        }
        return Ok(());
    }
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
        _ => anyhow::bail!(
            "redstage studio | docker list | scan [dossier] | pipeline <fichier.yaml> | run [sessions] | pentest [--input fichier] [--format json|html|sarif] [--fail-on high]"
        ),
    }
    Ok(())
}
