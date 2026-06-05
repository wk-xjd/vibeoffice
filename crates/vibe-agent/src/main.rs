use anyhow::Result;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;

mod agent_ipc;
mod application;
mod domain;
mod infrastructure;
mod services;
mod util;

use application::handler::RequestHandler;

#[derive(Parser)]
#[command(name = "vibe-agent")]
struct Args {
    /// Unix socket path to listen on
    #[arg(long)]
    socket: String,
}

/// Wait for stdin EOF — signals that the parent (gateway) process has died.
async fn wait_for_parent_death() {
    use tokio::io::AsyncReadExt;
    let mut stdin = tokio::io::stdin();
    let mut buf = [0u8; 1];
    // stdin.read returns Ok(0) on EOF = parent gone
    let _ = stdin.read(&mut buf).await;
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("vibe_agent=debug".parse()?))
        .init();

    let args = Args::parse();
    info!(socket = %args.socket, build = env!("VIBE_AGENT_BUILD"), "vibe-agent starting (ipc-split)");

    let server = vibe_ipc::IpcServer::bind(&args.socket).await?;
    let transport = server.accept().await?;

    let handler = RequestHandler::new();

    tokio::select! {
        result = handler.run(transport) => {
            result?;
        }
        _ = wait_for_parent_death() => {
            info!("Parent process died (stdin EOF), shutting down");
        }
    }

    info!("vibe-agent shutting down");
    Ok(())
}
