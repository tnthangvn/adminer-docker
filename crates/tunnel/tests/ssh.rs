#![cfg(unix)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ig_tunnel::{Error, HostKey, Local, Ssh, SshSignIn, Tunnel, Tunnels};
use tempfile::TempDir;
use tokio::io::AsyncReadExt;
use tokio_postgres::{Config, NoTls};

struct Lab {
    home: TempDir,
    keys: PathBuf,
    port: u16,
    tunnels: Tunnels,
}

impl Lab {
    fn new(config: &str) -> Option<Self> {
        Self::with(config, None)
    }

    fn with_agent(config: &str) -> Option<Self> {
        Self::with(config, Some(PathBuf::from(env::var_os("SSH_AUTH_SOCK")?)))
    }

    fn with(config: &str, agent: Option<PathBuf>) -> Option<Self> {
        let keys = PathBuf::from(env::var_os("TEST_SSH_DIR")?);
        let port: u16 = env::var("TEST_SSH_PORT").unwrap().parse().unwrap();
        let home = tempfile::tempdir().unwrap();
        let config = config
            .replace("{port}", &port.to_string())
            .replace("{keys}", keys.to_str().unwrap())
            .replace("{agent}", &env::var("SSH_AUTH_SOCK").unwrap())
            .replace("{bastion}", &env::var("TEST_SSH_CONTAINER").unwrap());
        fs::create_dir(home.path().join(".ssh")).unwrap();
        fs::write(home.path().join(".ssh/config"), config).unwrap();
        let tunnels = Tunnels::new(Local {
            home: home.path().to_owned(),
            user: "app".to_owned(),
            agent,
        });
        Some(Self {
            home,
            keys,
            port,
            tunnels,
        })
    }

    fn direct(&self, sign_in: SshSignIn) -> Ssh {
        Ssh {
            host: "127.0.0.1".to_owned(),
            user: Some("app".to_owned()),
            port: Some(self.port),
            sign_in,
        }
    }

    fn key(&self, name: &str, passphrase: Option<&str>) -> SshSignIn {
        SshSignIn::Key {
            path: self.keys.join(name).to_str().unwrap().to_owned(),
            passphrase: passphrase.map(str::to_owned),
        }
    }

    async fn open_trusting(&self, ssh: &Ssh) -> Result<Arc<Tunnel>, Error> {
        loop {
            match self.tunnels.open(ssh).await {
                Err(Error::HostUnknown(key)) => self
                    .tunnels
                    .trust_host(&key.host, key.port, &key.fingerprint)
                    .unwrap(),
                opened => return opened,
            }
        }
    }

    async fn error(&self, sign_in: SshSignIn) -> Error {
        self.open_trusting(&self.direct(sign_in))
            .await
            .err()
            .unwrap()
    }
}

fn named(host: &str, sign_in: SshSignIn) -> Ssh {
    Ssh {
        host: host.to_owned(),
        user: None,
        port: None,
        sign_in,
    }
}

fn password() -> SshSignIn {
    SshSignIn::Password {
        password: env::var("TEST_SSH_PASSWORD").unwrap(),
    }
}

fn in_bastion(command: &str) -> String {
    let container = env::var("TEST_SSH_CONTAINER").unwrap();
    let output = Command::new("docker")
        .args(["exec", &container, "sh", "-c", command])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

async fn ask_database(tunnel: &Arc<Tunnel>) -> i64 {
    let stream = tunnel.connect("db", 5432).await.unwrap();
    let (client, connection) = Config::new()
        .user("postgres")
        .password(env::var("POSTGRES_PASSWORD").unwrap())
        .connect_raw(stream, NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    let row = client
        .query_one(
            "SELECT sum(length(repeat('x', n))) FROM generate_series(1, 2000) n",
            &[],
        )
        .await
        .unwrap();
    let rows = client
        .query(
            "SELECT repeat('x', 1000) FROM generate_series(1, 5000)",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 5000);
    row.get(0)
}

const SUM: i64 = 2_001_000;

#[tokio::test]
async fn signs_in_with_a_password() {
    let Some(lab) = Lab::new("") else { return };

    let tunnel = lab.open_trusting(&lab.direct(password())).await.unwrap();
    assert_eq!(ask_database(&tunnel).await, SUM);

    let wrong = SshSignIn::Password {
        password: "wrong".to_owned(),
    };
    assert_eq!(lab.error(wrong).await, Error::LoginFailed);
}

#[tokio::test]
async fn signs_in_with_every_kind_of_key() {
    let Some(lab) = Lab::new("") else { return };
    let passphrase = env::var("TEST_SSH_PASSPHRASE").unwrap();

    for name in ["ed25519", "ecdsa", "rsa"] {
        let ssh = lab.direct(lab.key(name, None));
        let tunnel = lab.open_trusting(&ssh).await.expect(name);
        assert_eq!(ask_database(&tunnel).await, SUM);
    }
    for name in ["locked", "locked-ecdsa", "locked-pem", "locked-pkcs8"] {
        let ssh = lab.direct(lab.key(name, Some(&passphrase)));
        lab.open_trusting(&ssh).await.expect(name);
        assert_eq!(
            lab.error(lab.key(name, None)).await,
            Error::PassphraseRequired,
            "{name}"
        );
        assert_eq!(
            lab.error(lab.key(name, Some("wrong"))).await,
            Error::PassphraseWrong,
            "{name}"
        );
    }
    assert_eq!(
        lab.error(lab.key("stranger", None)).await,
        Error::LoginFailed
    );
    assert_eq!(
        lab.error(lab.key("missing", None)).await,
        Error::KeyUnreadable
    );
}

#[tokio::test]
async fn reads_the_key_and_address_from_the_config() {
    let Some(lab) = Lab::new(
        "Host prod\n  HostName 127.0.0.1\n  Port {port}\n  User app\n  IdentityFile {keys}/stranger\n  \
         IdentityFile {keys}/ed25519\n",
    ) else {
        return;
    };

    let tunnel = lab
        .open_trusting(&named("prod", SshSignIn::Config))
        .await
        .unwrap();
    assert_eq!(ask_database(&tunnel).await, SUM);
}

#[tokio::test]
async fn signs_in_with_the_agent() {
    let Some(lab) = Lab::with_agent(
        "Host prod only\n  HostName 127.0.0.1\n  Port {port}\nHost only\n  IdentitiesOnly yes\n  \
         IdentityFile {keys}/stranger\n",
    ) else {
        return;
    };

    let tunnel = lab
        .open_trusting(&named("prod", SshSignIn::Config))
        .await
        .unwrap();
    assert_eq!(ask_database(&tunnel).await, SUM);

    let only = lab
        .open_trusting(&named("only", SshSignIn::Config))
        .await
        .err();
    assert_eq!(only, Some(Error::LoginFailed));
    let by_public_half = lab.direct(lab.key("agent", None));
    lab.open_trusting(&by_public_half).await.unwrap();
}

#[tokio::test]
async fn uses_the_agent_named_in_the_config() {
    let config = "Host named\n  IdentityAgent \"{agent}\"\nHost variable\n  IdentityAgent $SSH_AUTH_SOCK\n\
                  Match originalhost off user app\n  IdentityAgent none\n\
                  Host *\n  HostName 127.0.0.1\n  Port {port}\n";
    let Some(without) = Lab::new(config) else {
        return;
    };
    let with = Lab::with_agent(config).unwrap();
    let error = async |lab: &Lab, host| {
        let ssh = named(host, SshSignIn::Config);
        lab.open_trusting(&ssh).await.err()
    };

    assert_eq!(error(&without, "named").await, None);
    assert_eq!(error(&without, "variable").await, Some(Error::LoginFailed));
    assert_eq!(error(&with, "variable").await, None);
    assert_eq!(error(&with, "off").await, Some(Error::LoginFailed));
    assert_eq!(error(&with, "other").await, None);
}

#[tokio::test]
async fn connects_through_a_proxy_command_and_ends_it() {
    let Some(lab) = Lab::new(
        "Host behind\n  HostName inner\n  ProxyCommand sh -c 'echo $$ >> {keys}/%n.pid; \
         docker exec -i {bastion} nc %h %p; true'\n\
         Host deep\n  HostName localhost\n  ProxyJump behind\nHost broken\n  ProxyCommand false\n\
         Host off\n  HostName 127.0.0.1\n  Port {port}\n  ProxyCommand none\n\
         Host *\n  IdentityFile {keys}/ed25519\n  ProxyCommand false %h\n",
    ) else {
        return;
    };
    let runs = || {
        let started = fs::read_to_string(lab.keys.join("behind.pid")).unwrap();
        let is_alive = |id: &str| {
            let signal = ["-0", "--", &format!("-{id}")].map(str::to_owned);
            let check = Command::new("kill").args(signal).output().unwrap();
            check.status.success()
        };
        started.lines().filter(|id| is_alive(id)).count()
    };

    for host in ["behind", "deep"] {
        let tunnel = lab
            .open_trusting(&named(host, SshSignIn::Config))
            .await
            .expect(host);
        assert_eq!(ask_database(&tunnel).await, SUM);
        assert_eq!(runs(), 1, "{host}");
        drop(tunnel);
        for _ in 0..50 {
            if runs() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(runs(), 0, "{host}");
    }
    let off = named("off", SshSignIn::Config);
    lab.open_trusting(&off).await.unwrap();
    let broken = lab
        .tunnels
        .open(&named("broken", SshSignIn::Config))
        .await
        .err();
    assert_eq!(broken, Some(Error::Unreachable));
    let injected = named("$(touch${IFS}{keys}/oops)", SshSignIn::Config);
    assert_eq!(
        lab.tunnels.open(&injected).await.err(),
        Some(Error::InvalidName)
    );
}

#[tokio::test]
async fn jumps_through_several_hosts() {
    let Some(lab) = Lab::new(
        "Host bastion\n  HostName 127.0.0.1\n  Port {port}\nHost inner\n  ProxyJump bastion\n\
         Host deep\n  HostName localhost\n  ProxyJump inner\nHost *\n  IdentityFile {keys}/ed25519\n",
    ) else {
        return;
    };

    let inner = lab
        .open_trusting(&named("inner", password()))
        .await
        .unwrap();
    assert_eq!(ask_database(&inner).await, SUM);
    let deep = lab
        .open_trusting(&named("deep", SshSignIn::Config))
        .await
        .unwrap();
    assert_eq!(ask_database(&deep).await, SUM);

    let recorded = fs::read_to_string(lab.home.path().join(".ssh/known_hosts")).unwrap();
    let names: Vec<_> = recorded
        .lines()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    let bastion = format!("[127.0.0.1]:{}", lab.port);
    assert_eq!(names, [bastion.as_str(), "inner", "localhost"]);
}

#[tokio::test]
async fn asks_about_an_unknown_host_and_refuses_a_changed_one() {
    let Some(lab) = Lab::new("") else { return };
    let ssh = lab.direct(password());
    let known_hosts = lab.home.path().join(".ssh/known_hosts");

    let Some(Error::HostUnknown(offered)) = lab.tunnels.open(&ssh).await.err() else {
        panic!("the host should be unknown");
    };
    let fingerprint = in_bastion("ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub");
    assert_eq!(
        offered,
        HostKey {
            host: "127.0.0.1".to_owned(),
            port: lab.port,
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint: fingerprint.split(' ').nth(1).unwrap().to_owned(),
        }
    );
    assert!(!known_hosts.exists());
    let trust = |fingerprint: &str| lab.tunnels.trust_host("127.0.0.1", lab.port, fingerprint);
    assert_eq!(trust("SHA256:other"), Err(Error::HostNotOffered));
    trust(&offered.fingerprint).unwrap();
    trust(&offered.fingerprint).unwrap();
    assert_eq!(fs::read_to_string(&known_hosts).unwrap().lines().count(), 1);
    lab.tunnels.open(&ssh).await.unwrap();

    let other = fs::read_to_string(lab.keys.join("stranger.pub")).unwrap();
    fs::write(&known_hosts, format!("[127.0.0.1]:{} {other}", lab.port)).unwrap();
    assert_eq!(
        lab.tunnels.open(&ssh).await.err(),
        Some(Error::HostChanged(offered.clone()))
    );
    assert!(matches!(
        trust(&offered.fingerprint),
        Err(Error::HostChanged(_))
    ));
}

#[tokio::test]
async fn shares_a_tunnel_reopens_a_broken_one_and_closes_an_unused_one() {
    let Some(lab) = Lab::new("") else { return };
    let mut ssh = lab.direct(password());
    ssh.user = Some("cut".to_owned());
    let sessions = || in_bastion("ps -o args | grep -c '[s]shd.*: cut'");

    let first = lab.open_trusting(&ssh).await.unwrap();
    let (second, third) = tokio::join!(lab.tunnels.open(&ssh), lab.tunnels.open(&ssh));
    assert!(Arc::ptr_eq(&first, &second.unwrap()));
    assert!(Arc::ptr_eq(&first, &third.unwrap()));
    let mut other = ssh.clone();
    other.sign_in = lab.key("ed25519", None);
    assert!(!Arc::ptr_eq(
        &first,
        &lab.tunnels.open(&other).await.unwrap()
    ));

    let mut stream = first.connect("db", 5432).await.unwrap();
    in_bastion("pkill -f 'sshd.*: cut'");
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut [0; 1]))
        .await
        .unwrap();
    assert!(!matches!(read, Ok(1..)));
    let reopened = lab.tunnels.open(&ssh).await.unwrap();
    assert!(!Arc::ptr_eq(&first, &reopened));
    assert_eq!(ask_database(&reopened).await, SUM);

    let stream = reopened.connect("db", 5432).await.unwrap();
    drop((first, reopened));
    assert_ne!(sessions().trim(), "0");
    drop(stream);
    for _ in 0..50 {
        if sessions().trim() == "0" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the unused tunnel is still open");
}

#[tokio::test]
async fn tells_an_unreachable_server_from_an_unreachable_database() {
    let Some(lab) = Lab::new("") else { return };

    let tunnel = lab.open_trusting(&lab.direct(password())).await.unwrap();
    assert_eq!(
        tunnel.connect("db", 1).await.err(),
        Some(Error::TargetUnreachable)
    );
    assert_eq!(ask_database(&tunnel).await, SUM);

    let mut nowhere = lab.direct(password());
    nowhere.port = Some(1);
    assert_eq!(
        lab.tunnels.open(&nowhere).await.err(),
        Some(Error::Unreachable)
    );
}
