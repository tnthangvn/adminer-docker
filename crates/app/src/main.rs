mod access_token;
mod environment;
mod listener;
mod network;
mod password;
mod running;
mod window;

use std::{
    env,
    error::Error,
    ffi::OsString,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use clap::{Args, Parser, Subcommand};
use ig_server::{LaunchCode, Local, NetworkAccess, ServerConfig, Store};
use running::Running;
use rust_embed::RustEmbed;

const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

#[derive(Parser)]
#[command(version, about = "Database manager that runs on this machine")]
struct Cli {
    #[command(flatten)]
    server: ServerArgs,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, PartialEq)]
struct ServerArgs {
    #[arg(
        long,
        help = "Port to listen on [default: 7432, or a free port when 7432 is busy]"
    )]
    port: Option<u16>,
    #[arg(long, help = "Do not open the browser")]
    no_open: bool,
    #[arg(
        long,
        value_name = "ADDRESS",
        default_value_t = LOCALHOST,
        hide_default_value = true,
        help = "Address to listen on, such as 0.0.0.0 to open the app to the network. Any address but 127.0.0.1 needs an access password [default: 127.0.0.1]"
    )]
    listen: IpAddr,
    #[arg(
        long,
        value_name = "NAME",
        value_parser = network::parse_host_name,
        help = "Name the app is opened with, such as the name of a reverse proxy. Repeatable, needs an access password"
    )]
    host_name: Vec<String>,
    #[arg(
        long,
        value_name = "PATH",
        help = "File with the access password. The other way to set it is ADMINER_INSTRUMENT_PASSWORD"
    )]
    password_file: Option<PathBuf>,
    #[arg(
        long,
        value_name = "PATH",
        help = "Folder with SQLite files that can be opened when the app is open to the network, where no other file can. Repeatable"
    )]
    sqlite_folder: Vec<PathBuf>,
}

impl ServerArgs {
    fn is_default(&self) -> bool {
        *self == Cli::parse_from([""]).server
    }

    fn network_access(
        &self,
        password: Option<OsString>,
    ) -> Result<Option<NetworkAccess>, Box<dyn Error>> {
        if self.listen == LOCALHOST && self.host_name.is_empty() && self.password_file.is_none() {
            return Ok(None);
        }
        let password = password::read(password, self.password_file.as_deref())?;
        if let Some(path) = self.sqlite_folder.iter().find(|path| !path.is_dir()) {
            return Err(format!("--sqlite-folder: {} is not a folder", path.display()).into());
        }
        let access = NetworkAccess::new(self.listen, self.host_name.clone(), password);
        Ok(Some(access.with_sqlite_folders(self.sqlite_folder.clone())))
    }

    fn link_host(&self) -> IpAddr {
        match self.listen {
            address if !address.is_unspecified() => address,
            IpAddr::V4(_) => LOCALHOST,
            IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        }
    }
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Stop the app that is running")]
    Quit,
    #[command(about = "Print the OpenAPI document as JSON")]
    Openapi,
}

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct UiDist;

fn main() -> ExitCode {
    let password = environment::take(password::VARIABLE);
    let token = environment::take(access_token::VARIABLE);
    run(Cli::parse(), password, token)
}

#[tokio::main]
async fn run(cli: Cli, password: Option<OsString>, token: Option<OsString>) -> ExitCode {
    let result = match cli.command {
        Some(Command::Quit) => quit().await,
        Some(Command::Openapi) => print_openapi(),
        None => serve(cli.server, password, token).await,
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

fn config_dir() -> Result<PathBuf, Box<dyn Error>> {
    Ok(ig_server::config_dir()
        .ok_or("cannot find the configuration folder, set ADMINER_INSTRUMENT_HOME")?)
}

async fn quit() -> Result<(), Box<dyn Error>> {
    if running::quit(&config_dir()?).await? {
        println!("Adminer Instrument has stopped.");
    } else {
        println!("Adminer Instrument is not running.");
    }
    Ok(())
}

async fn until_stopped(
    running: Option<Arc<Running>>,
    link: impl Fn() -> Result<String, Box<dyn Error>>,
) {
    let quit = async {
        match running {
            Some(running) => running.until_quit(link).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = quit => {}
    }
}

fn open_browser(config_dir: &Path, link: &str) {
    if window::open(config_dir, link) {
        return;
    }
    if let Err(error) = open::that_detached(link) {
        eprintln!("Could not open the browser ({error}). Open the address above yourself.");
    }
}

async fn serve(
    args: ServerArgs,
    password: Option<OsString>,
    token: Option<OsString>,
) -> Result<(), Box<dyn Error>> {
    let config_dir = config_dir()?;
    let running = Running::claim(&config_dir)
        .await
        .unwrap_or_else(|error| {
            eprintln!("Another start of the app will not find this one ({error}).");
            None
        })
        .map(Arc::new);
    let as_usual = args.is_default() && password.is_none() && token.is_none();
    if running.is_none()
        && as_usual
        && let Some(link) = running::link(&config_dir).await
    {
        println!("Adminer Instrument is already running at {link}");
        open_browser(&config_dir, &link);
        return Ok(());
    }
    let network = args.network_access(password)?;
    let token = access_token::given_or_random(token)?;
    let home = env::home_dir().ok_or("cannot find the home folder")?;
    let code = access_token::random()?;
    let launch_code = LaunchCode::new(code.clone());
    let listener = listener::bind(args.listen, args.port).await?;
    let port = listener.local_addr()?.port();
    let link_host = SocketAddr::new(args.link_host(), port);
    let url = move |fragment: String| format!("http://{link_host}/#{fragment}");
    println!(
        "Adminer Instrument is running at {}",
        url(format!("token={token}"))
    );
    if network.is_some() {
        print_network_notice(&args, port);
    }
    println!("Press Ctrl+C to stop.");
    let store = Store::new(config_dir.clone());
    let router = ig_server::build_router(ServerConfig {
        port,
        token,
        launch_code: Some(launch_code.clone()),
        network,
        assets: |path| UiDist::get(path).map(|file| file.data),
        store,
        ssh: Local::from_env(home),
    });

    if !args.no_open {
        open_browser(&config_dir, &url(format!("code={code}")));
    }

    let new_link = move || {
        let code = access_token::random()?;
        launch_code.renew(code.clone());
        Ok(url(format!("code={code}")))
    };

    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(until_stopped(running.clone(), new_link))
        .await?;
    Ok(())
}

fn print_network_notice(args: &ServerArgs, port: u16) {
    println!("That link works on this machine only. Do not share it.");
    match network::reachable_addresses(args.listen, port) {
        Ok(addresses) if addresses.is_empty() => {}
        Ok(addresses) => {
            println!("Other devices can open the app with the access password at:");
            for address in addresses {
                println!("  {address}");
            }
        }
        Err(error) => eprintln!("Could not list the addresses of this machine ({error})."),
    }
    if !args.host_name.is_empty() {
        println!("Names accepted: {}", args.host_name.join(", "));
    }
    if args.sqlite_folder.is_empty() {
        println!("SQLite files cannot be opened. Allow a folder with --sqlite-folder <PATH>.");
    }
    println!(
        "Warning: HTTP is not encrypted. On a network you do not trust, use ssh -L or a reverse proxy with TLS."
    );
    println!(
        "Everyone with the access password can use the saved profiles and see their passwords."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network_access(args: &[&str], password: Option<&str>) -> Result<bool, String> {
        let cli = Cli::try_parse_from([&["adminer-instrument"], args].concat())
            .map_err(|error| error.to_string())?;
        cli.server
            .network_access(password.map(OsString::from))
            .map(|network| network.is_some())
            .map_err(|error| error.to_string())
    }

    #[test]
    fn stays_on_this_machine_unless_asked() {
        let password = access_token::random().unwrap();

        let args = Cli::parse_from(["adminer-instrument"]).server;
        assert_eq!((args.listen, args.link_host()), (LOCALHOST, LOCALHOST));
        for args in [&[][..], &["--listen", "127.0.0.1"]] {
            assert_eq!(network_access(args, None), Ok(false));
            assert_eq!(network_access(args, Some(&password)), Ok(false));
        }
    }

    #[test]
    fn any_option_starts_an_app_of_its_own() {
        assert!(Cli::parse_from(["adminer-instrument"]).server.is_default());
        for args in [
            &["--port", "7432"][..],
            &["--no-open"],
            &["--listen", "0.0.0.0"],
        ] {
            let cli = Cli::parse_from([&["adminer-instrument"], args].concat());
            assert!(!cli.server.is_default(), "{args:?}");
        }
    }

    #[test]
    fn opening_to_the_network_needs_a_password() {
        let password = access_token::random().unwrap();

        for args in [
            ["--listen", "0.0.0.0"],
            ["--listen", "::"],
            ["--listen", "192.0.2.7"],
            ["--listen", "127.0.0.2"],
            ["--host-name", "db.example.com"],
        ] {
            assert!(network_access(&args, None).is_err(), "{args:?}");
            assert!(network_access(&args, Some("short")).is_err(), "{args:?}");
            assert_eq!(network_access(&args, Some(&password)), Ok(true));
        }
        assert!(network_access(&["--listen", "example.com"], Some(&password)).is_err());
        assert!(network_access(&["--password", &password], None).is_err());
    }

    #[test]
    fn sqlite_folders_have_to_exist() {
        let password = access_token::random().unwrap();
        let folder = env::temp_dir();
        let folder = folder.to_str().unwrap();
        let listen = ["--listen", "0.0.0.0", "--sqlite-folder", folder];

        assert_eq!(network_access(&listen, Some(&password)), Ok(true));
        let missing = [&listen[..], &["--sqlite-folder", "/nowhere/data"]].concat();
        let error = network_access(&missing, Some(&password)).unwrap_err();
        assert!(error.contains("/nowhere/data"), "{error}");
        assert_eq!(network_access(&listen[2..], None), Ok(false));
    }
}
