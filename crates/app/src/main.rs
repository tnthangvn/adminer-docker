mod access_token;
mod listener;

use std::{error::Error, process::ExitCode};

use clap::{Parser, Subcommand};
use ig_server::ServerConfig;
use rust_embed::RustEmbed;

#[derive(Parser)]
#[command(version, about = "Database manager that runs on this machine")]
struct Cli {
    #[arg(
        long,
        help = "Port to listen on [default: 7432, or a free port when 7432 is busy]"
    )]
    port: Option<u16>,
    #[arg(long, help = "Do not open the browser")]
    no_open: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Print the OpenAPI document as JSON")]
    Openapi,
}

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct UiDist;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Some(Command::Openapi) => print_openapi(),
        None => serve(cli.port, !cli.no_open).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print_openapi() -> Result<(), Box<dyn Error>> {
    println!("{}", ig_server::openapi().to_pretty_json()?);
    Ok(())
}

async fn serve(requested_port: Option<u16>, open_browser: bool) -> Result<(), Box<dyn Error>> {
    let token = access_token::from_env_or_random()?;
    let listener = listener::bind(requested_port).await?;
    let port = listener.local_addr()?.port();
    let url = format!("http://127.0.0.1:{port}/#token={token}");
    let router = ig_server::build_router(ServerConfig {
        port,
        token,
        assets: |path| UiDist::get(path).map(|file| file.data),
    });

    println!("Adminer Instrument is running at {url}");
    println!("Press Ctrl+C to stop.");
    if open_browser && let Err(error) = open::that_detached(&url) {
        eprintln!("Could not open the browser ({error}). Open the address above yourself.");
    }

    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
