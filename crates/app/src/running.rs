use std::{
    env,
    error::Error,
    fs::File,
    io::{self, ErrorKind},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    time::Duration,
};

use ig_server::folder;
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::{Instant, sleep, timeout},
};

use crate::access_token;

const LOCK: &str = "running.lock";
const NOTE: &str = "running";
const OPEN: &str = "open";
const QUIT: &str = "quit";
const RESTART: &str = "restart";
const VERSION: &str = "version";
const PROGRAM: &str = "program";
const RESTARTING: &str = "restarting";
const LONGEST_REQUEST: u64 = 256;
const ANSWER_TIME: Duration = Duration::from_secs(2);
const START_TIME: Duration = Duration::from_secs(3);
const STOP_TIME: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Quit,
    Restart,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Restarted {
    NotRunning,
    Now(String),
    WhenWorkIsDone,
    TooOld,
}

pub struct Running {
    listener: TcpListener,
    secret: String,
    program: Option<PathBuf>,
    _lock: File,
}

impl Running {
    pub async fn claim(dir: &Path) -> Result<Option<Self>, Box<dyn Error>> {
        folder::prepare(dir)?;
        let Some(lock) = folder::try_lock(&dir.join(LOCK))? else {
            return Ok(None);
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let secret = access_token::random()?;
        let note = format!("{} {secret}", listener.local_addr()?.port());
        folder::replace(&dir.join(NOTE), note.as_bytes())?;
        Ok(Some(Self {
            listener,
            secret,
            program: env::current_exe().ok(),
            _lock: lock,
        }))
    }

    pub fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }

    pub async fn until_stopped(&self, link: impl Fn() -> Result<String, Box<dyn Error>>) -> Stop {
        loop {
            let Ok((stream, _)) = self.listener.accept().await else {
                sleep(PAUSE).await;
                continue;
            };
            if let Ok(Ok(Some(stop))) = timeout(ANSWER_TIME, self.answer(stream, &link)).await {
                return stop;
            }
        }
    }

    async fn answer(
        &self,
        mut stream: TcpStream,
        link: impl Fn() -> Result<String, Box<dyn Error>>,
    ) -> Result<Option<Stop>, Box<dyn Error>> {
        let mut request = String::new();
        BufReader::new((&mut stream).take(LONGEST_REQUEST))
            .read_line(&mut request)
            .await?;
        let (secret, wish) = request.trim_end().split_once(' ').unwrap_or_default();
        if !bool::from(secret.as_bytes().ct_eq(self.secret.as_bytes())) {
            return Ok(None);
        }
        match wish {
            OPEN => {
                let link = link().map_err(|error| error.to_string())?;
                stream.write_all(link.as_bytes()).await?;
            }
            QUIT => return Ok(Some(Stop::Quit)),
            RESTART if self.program().is_some_and(Path::is_file) => {
                stream.write_all(RESTARTING.as_bytes()).await?;
                return Ok(Some(Stop::Restart));
            }
            RESTART => {
                stream
                    .write_all(b"the file of the app that is running is gone")
                    .await?;
            }
            VERSION => {
                stream
                    .write_all(env!("CARGO_PKG_VERSION").as_bytes())
                    .await?;
            }
            PROGRAM => {
                let program = self.program().unwrap_or(Path::new(""));
                stream
                    .write_all(program.to_string_lossy().as_bytes())
                    .await?;
            }
            _ => {}
        }
        Ok(None)
    }
}

pub async fn link(dir: &Path) -> Option<String> {
    first_answer(dir, OPEN, |link| !link.is_empty()).await
}

pub async fn version(dir: &Path) -> Option<String> {
    first_answer(dir, VERSION, |_| true).await
}

pub async fn program(dir: &Path) -> Option<PathBuf> {
    first_answer(dir, PROGRAM, |_| true)
        .await
        .map(PathBuf::from)
}

async fn first_answer(dir: &Path, wish: &str, is_enough: impl Fn(&str) -> bool) -> Option<String> {
    let deadline = Instant::now() + START_TIME;
    loop {
        match ask(dir, wish).await {
            Ok(answer) if is_enough(&answer) => return Some(answer),
            _ if Instant::now() >= deadline => return None,
            _ => sleep(PAUSE).await,
        }
    }
}

pub async fn restart(dir: &Path) -> Result<Restarted, Box<dyn Error>> {
    restart_within(dir, STOP_TIME).await
}

async fn restart_within(dir: &Path, limit: Duration) -> Result<Restarted, Box<dyn Error>> {
    let deadline = Instant::now() + limit;
    let before = loop {
        if is_free(dir)? {
            return Ok(Restarted::NotRunning);
        }
        let note = folder::read(&dir.join(NOTE))?;
        match ask(dir, RESTART).await {
            Ok(answer) if answer == RESTARTING => break note,
            Ok(answer) if answer.is_empty() => return Ok(Restarted::TooOld),
            Ok(answer) => return Err(answer.into()),
            Err(_) if Instant::now() >= deadline => {
                return Err(
                    "the app that is running does not answer, it may still be working".into(),
                );
            }
            Err(_) => sleep(PAUSE).await,
        }
    };
    while Instant::now() < deadline {
        sleep(PAUSE).await;
        if folder::read(&dir.join(NOTE))? != before
            && let Ok(version) = ask(dir, VERSION).await
        {
            return Ok(Restarted::Now(version));
        }
    }
    if is_free(dir)? {
        return Err("the app has stopped, but it did not start again".into());
    }
    Ok(Restarted::WhenWorkIsDone)
}

pub async fn quit(dir: &Path) -> Result<bool, Box<dyn Error>> {
    if is_free(dir)? {
        return Ok(false);
    }
    let deadline = Instant::now() + STOP_TIME;
    let mut asked = false;
    loop {
        asked = asked || ask(dir, QUIT).await.is_ok();
        sleep(PAUSE).await;
        if is_free(dir)? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Err("the app did not stop in time, it may still be working".into());
        }
    }
}

fn is_free(dir: &Path) -> io::Result<bool> {
    match folder::try_lock(&dir.join(LOCK)) {
        Ok(lock) => Ok(lock.is_some()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

async fn ask(dir: &Path, wish: &str) -> Result<String, Box<dyn Error>> {
    let note = folder::read(&dir.join(NOTE))?.ok_or("nothing is running")?;
    let note = String::from_utf8(note)?;
    let (port, secret) = note.split_once(' ').ok_or("the note is damaged")?;
    let port: u16 = port.parse()?;
    let conversation = async {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        stream
            .write_all(format!("{secret} {wish}\n").as_bytes())
            .await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        io::Result::Ok(answer)
    };
    Ok(timeout(ANSWER_TIME, conversation).await??)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "http://127.0.0.1:7432/#code=once";

    fn give_link() -> Result<String, Box<dyn Error>> {
        Ok(LINK.to_owned())
    }

    #[tokio::test]
    async fn a_second_start_gets_a_link_from_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let first = Running::claim(dir.path()).await.unwrap().unwrap();

        assert!(Running::claim(dir.path()).await.unwrap().is_none());
        tokio::select! {
            _ = first.until_stopped(give_link) => panic!("nobody asked to quit"),
            link = link(dir.path()) => assert_eq!(link.as_deref(), Some(LINK)),
        }
    }

    #[tokio::test]
    async fn quit_waits_until_the_app_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!quit(dir.path()).await.unwrap());
        let app = Running::claim(dir.path()).await.unwrap().unwrap();

        let stop = async move { app.until_stopped(give_link).await };
        let (stop, stopped) = tokio::join!(stop, quit(dir.path()));

        assert_eq!(stop, Stop::Quit);
        assert!(stopped.unwrap());
        assert!(!quit(dir.path()).await.unwrap());
        assert!(Running::claim(dir.path()).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn only_the_note_opens_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = Running::claim(dir.path()).await.unwrap().unwrap();
        let port = app.listener.local_addr().unwrap().port();
        let strangers = async {
            for line in [
                "quit\n",
                " quit\n",
                "wrong quit\n",
                "wrong restart\n",
                "wrong version\n",
                "GET / HTTP/1.1\r\n",
                "\n",
            ] {
                let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                    .await
                    .unwrap();
                stream.write_all(line.as_bytes()).await.unwrap();
                let mut answer = String::new();
                let _ = stream.read_to_string(&mut answer).await;
                assert_eq!(answer, "", "{line:?}");
            }
        };

        tokio::select! {
            _ = app.until_stopped(give_link) => panic!("a stranger stopped the app"),
            () = strangers => {}
        }
    }

    const LIMIT: Duration = Duration::from_millis(1500);

    async fn claimed(dir: &Path) -> Running {
        Running::claim(dir).await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn tells_its_version_and_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let app = claimed(dir.path()).await;

        tokio::select! {
            _ = app.until_stopped(give_link) => panic!("nobody asked to stop"),
            answers = async { (version(dir.path()).await, program(dir.path()).await) } => {
                assert_eq!(answers.0.as_deref(), Some(env!("CARGO_PKG_VERSION")));
                assert_eq!(answers.1, env::current_exe().ok());
            }
        }
    }

    #[tokio::test]
    async fn restart_waits_until_the_next_app_answers() {
        let dir = tempfile::tempdir().unwrap();
        let app = claimed(dir.path()).await;
        let apps = async {
            assert_eq!(app.until_stopped(give_link).await, Stop::Restart);
            assert_eq!(app.program(), env::current_exe().ok().as_deref());
            drop(app);
            claimed(dir.path()).await.until_stopped(give_link).await
        };

        let restarted = tokio::select! {
            _ = apps => panic!("nobody asked the next app to stop"),
            restarted = restart_within(dir.path(), LIMIT) => restarted.unwrap(),
        };

        assert_eq!(
            restarted,
            Restarted::Now(env!("CARGO_PKG_VERSION").to_owned())
        );
    }

    #[tokio::test]
    async fn restart_starts_nothing_when_nothing_runs() {
        let dir = tempfile::tempdir().unwrap();
        let restarted = restart_within(dir.path(), LIMIT).await.unwrap();
        assert_eq!(restarted, Restarted::NotRunning);
        assert!(!dir.path().join(NOTE).exists());

        drop(claimed(dir.path()).await);
        let restarted = restart_within(dir.path(), LIMIT).await.unwrap();
        assert_eq!(restarted, Restarted::NotRunning);
    }

    #[tokio::test]
    async fn an_app_that_is_working_is_left_alone_and_can_still_be_told_to_quit() {
        let dir = tempfile::tempdir().unwrap();
        let app = claimed(dir.path()).await;
        let (work_is_done, work) = tokio::sync::oneshot::channel();
        let working = async move {
            assert_eq!(app.until_stopped(give_link).await, Stop::Restart);
            assert_eq!(app.until_stopped(give_link).await, Stop::Restart);
            assert_eq!(app.until_stopped(give_link).await, Stop::Quit);
            work.await.unwrap();
        };
        let user = async {
            for _ in 0..2 {
                let restarted = restart_within(dir.path(), LIMIT).await.unwrap();
                assert_eq!(restarted, Restarted::WhenWorkIsDone);
            }
            assert!(ask(dir.path(), QUIT).await.is_ok());
            work_is_done.send(()).unwrap();
        };

        tokio::join!(working, user);
        assert!(is_free(dir.path()).unwrap());
    }

    #[tokio::test]
    async fn restart_tells_when_the_app_does_not_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let app = claimed(dir.path()).await;
        let stop = async move { app.until_stopped(give_link).await };

        let (_, restarted) = tokio::join!(stop, restart_within(dir.path(), LIMIT));

        assert!(restarted.unwrap_err().to_string().contains("did not start"));
    }

    #[tokio::test]
    async fn an_app_without_its_file_refuses_to_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = claimed(dir.path()).await;
        app.program = Some(dir.path().join("deleted"));

        tokio::select! {
            _ = app.until_stopped(give_link) => panic!("the app must keep running"),
            restarted = restart_within(dir.path(), LIMIT) => {
                assert!(restarted.unwrap_err().to_string().contains("is gone"));
            }
        }
    }

    #[tokio::test]
    async fn an_app_that_does_not_know_restart_is_too_old() {
        let dir = tempfile::tempdir().unwrap();
        let app = claimed(dir.path()).await;
        let old_app = async {
            loop {
                let (mut stream, _) = app.listener.accept().await.unwrap();
                let mut request = String::new();
                BufReader::new(&mut stream)
                    .read_line(&mut request)
                    .await
                    .unwrap();
            }
        };

        tokio::select! {
            () = old_app => {}
            (restarted, version) = async {
                (restart_within(dir.path(), LIMIT).await, version(dir.path()).await)
            } => {
                assert_eq!(restarted.unwrap(), Restarted::TooOld);
                assert_eq!(version.as_deref(), Some(""));
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_note_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let _app = Running::claim(dir.path()).await.unwrap().unwrap();

        let mode = std::fs::metadata(dir.path().join(NOTE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
