use anyhow::Result;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;
use vibe_executor::application::handler::RequestHandler;

#[derive(Parser)]
#[command(name = "vibe-executor")]
struct Args {
    /// Unix socket path to listen on
    #[arg(long)]
    socket: String,

    /// Path to officecli binary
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
        .with_env_filter(EnvFilter::from_default_env().add_directive("vibe_executor=debug".parse()?))
        .init();

    let args = Args::parse();
    info!(socket = %args.socket, officecli = %args.officecli_path, "vibe-executor starting");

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

    info!("vibe-executor shutting down");
    Ok(())
}
