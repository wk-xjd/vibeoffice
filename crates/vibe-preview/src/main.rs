use anyhow::Result;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;

mod application;
mod domain;
mod infrastructure;

use application::handler::RequestHandler;

#[derive(Parser)]
#[command(name = "vibe-preview")]
struct Args {
    /// Unix socket path to listen on
    #[arg(long)]
    socket: String,

    /// Path to officecli binary (for view html)
    #[arg(long, default_value = "officecli")]
    officecli_path: String,
}

async fn wait_for_parent_death() {
    use tokio::io::AsyncReadExt;
    let mut stdin = tokio::io::stdin();
    let mut buf = [0u8; 1];
    let _ = stdin.read(&mut buf).await;
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("vibe_preview=debug".parse()?))
        .init();

    let args = Args::parse();
    info!(socket = %args.socket, "vibe-preview starting");

    let server = vibe_ipc::IpcServer::bind(&args.socket).await?;
    let transport = server.accept().await?;

    let handler = RequestHandler::new(args.officecli_path);

    tokio::select! {
        result = handler.run(transport) => {
            result?;
        }
        _ = wait_for_parent_death() => {
            info!("Parent process died (stdin EOF), shutting down");
        }
    }

    info!("vibe-preview shutting down");
    Ok(())
}
