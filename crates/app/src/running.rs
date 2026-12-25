use std::{
    error::Error,
    fs::File,
    io::{self, ErrorKind},
    net::Ipv4Addr,
    path::Path,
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
const LONGEST_REQUEST: u64 = 256;
const ANSWER_TIME: Duration = Duration::from_secs(2);
const START_TIME: Duration = Duration::from_secs(3);
const STOP_TIME: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

pub struct Running {
    listener: TcpListener,
    secret: String,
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
            _lock: lock,
        }))
    }

    pub async fn until_quit(&self, link: impl Fn() -> Result<String, Box<dyn Error>>) {
        loop {
            let Ok((stream, _)) = self.listener.accept().await else {
                sleep(PAUSE).await;
                continue;
            };
            if let Ok(Ok(true)) = timeout(ANSWER_TIME, self.answer(stream, &link)).await {
                return;
            }
        }
    }

    async fn answer(
        &self,
        mut stream: TcpStream,
        link: impl Fn() -> Result<String, Box<dyn Error>>,
    ) -> Result<bool, Box<dyn Error>> {
        let mut request = String::new();
        BufReader::new((&mut stream).take(LONGEST_REQUEST))
            .read_line(&mut request)
            .await?;
        let (secret, wish) = request.trim_end().split_once(' ').unwrap_or_default();
        if !bool::from(secret.as_bytes().ct_eq(self.secret.as_bytes())) {
            return Ok(false);
        }
        match wish {
            OPEN => {
                let link = link().map_err(|error| error.to_string())?;
                stream.write_all(link.as_bytes()).await?;
            }
            QUIT => return Ok(true),
            _ => {}
        }
        Ok(false)
    }
}

pub async fn link(dir: &Path) -> Option<String> {
    let deadline = Instant::now() + START_TIME;
    loop {
        match ask(dir, OPEN).await {
            Ok(link) if !link.is_empty() => return Some(link),
            _ if Instant::now() >= deadline => return None,
            _ => sleep(PAUSE).await,
        }
    }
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
            () = first.until_quit(give_link) => panic!("nobody asked to quit"),
            link = link(dir.path()) => assert_eq!(link.as_deref(), Some(LINK)),
        }
    }

    #[tokio::test]
    async fn quit_waits_until_the_app_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!quit(dir.path()).await.unwrap());
        let app = Running::claim(dir.path()).await.unwrap().unwrap();

        let stop = async move { app.until_quit(give_link).await };
        let ((), stopped) = tokio::join!(stop, quit(dir.path()));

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
            () = app.until_quit(give_link) => panic!("a stranger stopped the app"),
            () = strangers => {}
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
