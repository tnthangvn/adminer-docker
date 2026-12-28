mod access_token;
mod detached;
mod environment;
mod listener;
mod network;
mod next_start;
mod password;
mod running;
mod window;

use std::{
    env,
    error::Error,
    ffi::OsString,
    future::pending,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use clap::{Args, Parser, Subcommand};
use ig_server::{LaunchCode, Local, NetworkAccess, ServerConfig, Store};
use next_start::NextStart;
use running::{Restarted, Running, Stop};
use rust_embed::RustEmbed;
use tokio::{net::TcpListener, sync::watch};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const STILL_WORKING: &str = "The app that is running is still working. It changes to the new version when that work is done.";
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
    #[command(about = "Restart the app that is running, to use a new version")]
    Restart,
    #[command(about = "Print the OpenAPI document as JSON")]
    Openapi,
}

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct UiDist;

struct Given {
    password: Option<OsString>,
    token: Option<OsString>,
    kept_port: Option<OsString>,
}

fn main() -> ExitCode {
    let given = Given {
        password: environment::take(password::VARIABLE),
        token: environment::take(access_token::VARIABLE),
        kept_port: environment::take(next_start::PORT_VARIABLE),
    };
    match run(Cli::parse(), given) {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(next)) => next.run(),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn run(cli: Cli, given: Given) -> Result<Option<NextStart>, Box<dyn Error>> {
    match cli.command {
        Some(Command::Quit) => quit().await?,
        Some(Command::Restart) => restart().await?,
        Some(Command::Openapi) => print_openapi()?,
        None => return serve(cli.server, given).await,
    }
    Ok(None)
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

async fn restart() -> Result<(), Box<dyn Error>> {
    let config_dir = config_dir()?;
    match running::restart(&config_dir).await? {
        Restarted::NotRunning => println!("Adminer Instrument is not running."),
        Restarted::Now(version) => {
            println!("Adminer Instrument {version} is running now.");
            if version != VERSION {
                println!(
                    "It was started from another file than this one, which is version {VERSION}."
                );
            }
        }
        Restarted::WhenWorkIsDone => println!("{STILL_WORKING}"),
        Restarted::TooOld => replace_old_app(&config_dir).await?,
    }
    Ok(())
}

async fn replace_old_app(config_dir: &Path) -> Result<(), Box<dyn Error>> {
    let program = env::current_exe()?;
    running::quit(config_dir)
        .await
        .map_err(|error| format!("{error}. When it has stopped, start it again"))?;
    detached::start(&program, &["--no-open".into()]).map_err(|error| {
        format!("the old version has stopped, the new one cannot start: {error}")
    })?;
    let link = running::link(config_dir)
        .await
        .ok_or("the old version has stopped, but the new one did not start. Start it yourself")?;
    println!("Adminer Instrument {VERSION} is running now, at {link}");
    println!(
        "The old version could not hand over its options, such as --port or --listen. If you used any, stop the app and start it with them again."
    );
    println!("Stop it with: adminer-instrument quit");
    if window::is_in_front_of_the_user() {
        open_browser(config_dir, &link);
    } else {
        println!("The link works once, within a minute. For a new one, run: adminer-instrument");
        if let Some(port) = port_of(&link) {
            println!(
                "To open it from another machine, first run there: ssh -L {port}:127.0.0.1:{port} you@this-machine"
            );
        }
    }
    Ok(())
}

fn port_of(link: &str) -> Option<u16> {
    let (_, address) = link.split_once("://")?;
    let (host, _) = address.split_once('/')?;
    host.parse().ok().map(|address: SocketAddr| address.port())
}

#[cfg(unix)]
async fn until_terminated() {
    use tokio::signal::unix::{SignalKind, signal};

    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            terminate.recv().await;
        }
        Err(_) => pending().await,
    }
}

#[cfg(not(unix))]
async fn until_terminated() {
    pending().await
}

async fn until_stopped(
    running: Option<&Running>,
    link: impl Fn() -> Result<String, Box<dyn Error>>,
) -> Stop {
    let asked = async {
        match running {
            Some(running) => running.until_stopped(link).await,
            None => pending().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => Stop::Quit,
        () = until_terminated() => Stop::Quit,
        stop = asked => stop,
    }
}

async fn wait_for_restart(
    listener: TcpListener,
    running: Option<&Running>,
    stop: &watch::Sender<Option<Stop>>,
) {
    let mut first = stop.subscribe();
    let first = first.wait_for(Option::is_some).await.map(|stop| *stop);
    if !matches!(first, Ok(Some(Stop::Restart))) {
        drop(listener);
        return pending().await;
    }
    let change_of_mind = async {
        loop {
            let next = until_stopped(running, || Err("the app is restarting".into())).await;
            stop.send_replace(Some(next));
        }
    };
    tokio::join!(listener::refuse_connections(&listener), change_of_mind);
}

fn open_browser(config_dir: &Path, link: &str) {
    if window::open(config_dir, link) {
        return;
    }
    if let Err(error) = open::that_detached(link) {
        eprintln!("Could not open the browser ({error}). Open the address above yourself.");
    }
}

async fn claim(config_dir: &Path) -> Option<Arc<Running>> {
    Running::claim(config_dir)
        .await
        .unwrap_or_else(|error| {
            eprintln!("Another start of the app will not find this one ({error}).");
            None
        })
        .map(Arc::new)
}

fn is_same_file(running: &Path, this: &Path) -> bool {
    match (running.canonicalize(), this.canonicalize()) {
        (Ok(running), Ok(this)) => running == this,
        _ => false,
    }
}

async fn would_become_this_version(config_dir: &Path, version: &str) -> bool {
    if version.is_empty() || version == VERSION {
        return false;
    }
    let running = running::program(config_dir).await;
    running
        .zip(env::current_exe().ok())
        .is_some_and(|(running, this)| is_same_file(&running, &this))
}

async fn link_of_running_app(config_dir: &Path) -> Option<String> {
    let version = running::version(config_dir).await?;
    if would_become_this_version(config_dir, &version).await {
        match running::restart(config_dir).await {
            Ok(Restarted::WhenWorkIsDone) => {
                println!("{STILL_WORKING}");
                return None;
            }
            Ok(_) => {}
            Err(error) => eprintln!("Could not restart version {version} ({error})."),
        }
    }
    running::link(config_dir).await
}

async fn serve(args: ServerArgs, given: Given) -> Result<Option<NextStart>, Box<dyn Error>> {
    let config_dir = config_dir()?;
    let mut running = claim(&config_dir).await;
    let as_usual = args.is_default() && given.password.is_none() && given.token.is_none();
    if running.is_none() && as_usual {
        if let Some(link) = link_of_running_app(&config_dir).await {
            println!("Adminer Instrument is already running at {link}");
            open_browser(&config_dir, &link);
            return Ok(None);
        }
        running = claim(&config_dir).await;
    }
    let kept_port = next_start::kept_port(given.kept_port);
    let network = args.network_access(given.password.clone())?;
    let token = access_token::given_or_random(given.token)?;
    let home = env::home_dir().ok_or("cannot find the home folder")?;
    let code = access_token::random()?;
    let launch_code = LaunchCode::new(code.clone());
    let listener = listener::bind_again(args.listen, kept_port, args.port).await?;
    let port = listener.local_addr()?.port();
    let (listener, kept_listener) = listener::share(listener)?;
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
        token: token.clone(),
        launch_code: Some(launch_code.clone()),
        network,
        assets: |path| UiDist::get(path).map(|file| file.data),
        store,
        ssh: Local::from_env(home),
    });

    if !args.no_open && kept_port.is_none() {
        open_browser(&config_dir, &url(format!("code={code}")));
    }

    let new_link = move || {
        let code = access_token::random()?;
        launch_code.renew(code.clone());
        Ok(url(format!("code={code}")))
    };

    let stop = watch::Sender::new(None);
    let first_stop = {
        let (stop, running) = (stop.clone(), running.clone());
        async move {
            let first = until_stopped(running.as_deref(), new_link).await;
            stop.send_replace(Some(first));
        }
    };
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let server = axum::serve(listener, service).with_graceful_shutdown(first_stop);
    tokio::select! {
        result = server.into_future() => result?,
        () = wait_for_restart(kept_listener, running.as_deref(), &stop) => {}
    }
    if *stop.borrow() != Some(Stop::Restart) {
        return Ok(None);
    }
    Ok(running
        .as_deref()
        .and_then(Running::program)
        .map(|program| NextStart {
            program: program.to_owned(),
            port,
            token,
            password: given.password,
        }))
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
    fn finds_the_port_in_a_link() {
        for (link, port) in [
            ("http://127.0.0.1:7432/#code=once", Some(7432)),
            ("http://[::1]:7511/#code=once", Some(7511)),
            ("http://127.0.0.1/", None),
            ("", None),
        ] {
            assert_eq!(port_of(link), port, "{link}");
        }
    }

    #[test]
    fn only_the_same_file_counts_as_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let [this, copy, missing] = ["app", "copy", "missing"].map(|name| dir.path().join(name));
        std::fs::write(&this, "app").unwrap();
        std::fs::write(&copy, "app").unwrap();

        assert!(is_same_file(&this, &this));
        assert!(is_same_file(&dir.path().join(".").join("app"), &this));
        assert!(!is_same_file(&copy, &this));
        assert!(!is_same_file(&missing, &this));
        assert!(!is_same_file(&missing, &missing));
        assert!(!is_same_file(Path::new(""), &this));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&this, &missing).unwrap();
            assert!(is_same_file(&missing, &this));
        }
    }

    #[tokio::test]
    async fn a_plain_start_restarts_only_another_version_of_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let running = Running::claim(dir.path()).await.unwrap().unwrap();
        let no_link = || Err("not needed".into());

        tokio::select! {
            _ = running.until_stopped(no_link) => panic!("nobody asked to stop"),
            () = async {
                assert!(would_become_this_version(dir.path(), "0.0.1").await);
                assert!(!would_become_this_version(dir.path(), VERSION).await);
                assert!(!would_become_this_version(dir.path(), "").await);
            } => {}
        }
    }

    #[tokio::test]
    async fn a_restart_can_still_become_a_quit() {
        let dir = tempfile::tempdir().unwrap();
        let running = Running::claim(dir.path()).await.unwrap().unwrap();
        let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
        let stop = watch::Sender::new(Some(Stop::Restart));
        let mut changes = stop.subscribe();

        tokio::select! {
            () = wait_for_restart(listener, Some(&running), &stop) => unreachable!(),
            _ = running::quit(dir.path()) => panic!("the app still runs"),
            stop = changes.wait_for(|stop| *stop == Some(Stop::Quit)) => assert!(stop.is_ok()),
        }
    }

    #[tokio::test]
    async fn quit_gives_the_port_back_at_once() {
        let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let stop = watch::Sender::new(Some(Stop::Quit));

        tokio::select! {
            biased;
            () = wait_for_restart(listener, None, &stop) => unreachable!(),
            () = tokio::task::yield_now() => {}
        }

        assert!(TcpListener::bind(address).await.is_ok());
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
