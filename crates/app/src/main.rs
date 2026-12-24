mod access_token;
mod listener;

use std::{env, error::Error, process::ExitCode};

use clap::{Parser, Subcommand};
use ig_server::{LaunchCode, Local, ServerConfig, Store};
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
    let config_dir = ig_server::config_dir()
        .ok_or("cannot find the configuration folder, set ADMINER_INSTRUMENT_HOME")?;
    let home = env::home_dir().ok_or("cannot find the home folder")?;
    let code = if open_browser {
        Some(access_token::random()?)
    } else {
        None
    };
    let listener = listener::bind(requested_port).await?;
    let port = listener.local_addr()?.port();
    let url = |fragment: String| format!("http://127.0.0.1:{port}/#{fragment}");
    println!(
        "Adminer Instrument is running at {}",
        url(format!("token={token}"))
    );
    println!("Press Ctrl+C to stop.");
    let router = ig_server::build_router(ServerConfig {
        port,
        token,
        launch_code: code.clone().map(LaunchCode::new),
        assets: |path| UiDist::get(path).map(|file| file.data),
        store: Store::new(config_dir),
        ssh: Local::from_env(home),
    });

    if let Some(code) = code
        && let Err(error) = open::that_detached(url(format!("code={code}")))
    {
        eprintln!("Could not open the browser ({error}). Open the address above yourself.");
    }

    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
