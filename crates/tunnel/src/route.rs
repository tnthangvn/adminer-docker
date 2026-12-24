use std::env;
use std::path::{Path, PathBuf};

use crate::auth::{Identity, SignIn};
use crate::config::{Config, Jump, Proxy, Settings, anchor, expand};
use crate::{Error, Local, Ssh, SshSignIn};

const DEFAULT_KEYS: [&str; 3] = ["id_rsa", "id_ecdsa", "id_ed25519"];
const AGENT_VARIABLE: &str = "SSH_AUTH_SOCK";

pub struct Route {
    pub command: Option<String>,
    pub hops: Vec<Hop>,
}

pub struct Hop {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub sign_in: SignIn,
}

struct Stop<'a> {
    alias: &'a str,
    port: u16,
    user: String,
    settings: Settings,
}

pub fn route(local: &Local, ssh: &Ssh) -> Result<Route, Error> {
    let config = Config::read(local);
    let mut stops = vec![Jump {
        user: ssh.user.clone(),
        host: ssh.host.clone(),
        port: ssh.port,
    }];
    let command = first_command(&config, &mut stops);
    let stops: Vec<_> = stops
        .iter()
        .map(|jump| Stop::new(local, &config, jump))
        .collect();
    let command = match command {
        Some(command) => Some(stops[0].fill_in(&command)?),
        None => None,
    };
    let hops = stops
        .iter()
        .enumerate()
        .map(|(index, stop)| {
            Ok(Hop {
                host: stop.settings.hostname.clone(),
                port: stop.port,
                user: stop.user.clone(),
                sign_in: stop.sign_in(local, &ssh.sign_in, index + 1 == stops.len())?,
            })
        })
        .collect::<Result<_, Error>>()?;
    Ok(Route { command, hops })
}

fn first_command(config: &Config, stops: &mut Vec<Jump>) -> Option<String> {
    let mut seen = Vec::new();
    loop {
        let first = &stops[0];
        if seen.contains(&first.host) {
            return None;
        }
        seen.push(first.host.clone());
        match config.resolve(&first.host, first.user.as_deref()).proxy {
            Proxy::Direct => return None,
            Proxy::Command(command) => return Some(command),
            Proxy::Jump(jumps) => {
                stops.splice(0..0, jumps);
            }
        }
    }
}

impl<'a> Stop<'a> {
    fn new(local: &Local, config: &Config, jump: &'a Jump) -> Self {
        let settings = config.resolve(&jump.host, jump.user.as_deref());
        Self {
            alias: &jump.host,
            port: jump.port.or(settings.port).unwrap_or(22),
            user: settings.user.clone().unwrap_or_else(|| local.user.clone()),
            settings,
        }
    }

    fn fill_in(&self, command: &str) -> Result<String, Error> {
        let port = self.port.to_string();
        let tokens = [
            ('h', &*self.settings.hostname),
            ('n', self.alias),
            ('p', &port),
            ('r', &self.user),
        ];
        let is_used = |name| expand(command, &[(name, "\0")]).contains('\0');
        let is_risky = |(name, value): &(char, &str)| is_used(*name) && !is_shell_safe(value);
        if tokens.iter().any(is_risky) {
            return Err(Error::InvalidName);
        }
        Ok(expand(command, &tokens))
    }

    fn sign_in(&self, local: &Local, chosen: &SshSignIn, is_target: bool) -> Result<SignIn, Error> {
        let settings = &self.settings;
        let home = local.home.to_string_lossy();
        let port = self.port.to_string();
        let mut tokens = vec![
            ('d', &*home),
            ('h', &settings.hostname),
            ('n', self.alias),
            ('p', &port),
            ('r', &self.user),
            ('u', &local.user),
        ];
        let user_id = user_id();
        if let Some(id) = &user_id {
            tokens.push(('i', id));
        }
        let agent = || agent(local, settings.identity_agent.as_deref(), &tokens);
        let (chosen_path, passphrase) = match chosen {
            SshSignIn::Key { path, passphrase } => (
                Some(anchor(&home, path)),
                passphrase.as_deref().filter(|text| !text.is_empty()),
            ),
            _ => (None, None),
        };
        match (chosen, &chosen_path) {
            (SshSignIn::Password { password }, _) if is_target => {
                return Ok(SignIn::Password(password.clone()));
            }
            (_, Some(path)) if is_target => {
                return Ok(SignIn::Keys {
                    identities: vec![Identity::load(Path::new(path), passphrase)?],
                    identities_only: true,
                    agent: agent(),
                });
            }
            _ => {}
        }
        let files = if settings.identity_files.is_empty() {
            DEFAULT_KEYS.map(str::to_owned).to_vec()
        } else {
            settings.identity_files.clone()
        };
        let identities = files
            .iter()
            .map(|file| anchor(&home, &expand(file, &tokens)))
            .filter_map(|path| {
                let passphrase = passphrase.filter(|_| chosen_path.as_ref() == Some(&path));
                Identity::load(Path::new(&path), passphrase).ok()
            })
            .collect();
        Ok(SignIn::Keys {
            identities,
            identities_only: settings.identities_only,
            agent: agent(),
        })
    }
}

fn is_shell_safe(name: &str) -> bool {
    !name.starts_with('-')
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || "._-:@+".contains(char))
}

fn agent(local: &Local, setting: Option<&str>, tokens: &[(char, &str)]) -> Option<PathBuf> {
    let variable = |name: &str| match name {
        AGENT_VARIABLE => local.agent.clone(),
        name => env::var_os(name).map(PathBuf::from),
    };
    let setting = match setting {
        None | Some(AGENT_VARIABLE) => return local.agent.clone(),
        Some(none) if none.eq_ignore_ascii_case("none") => return None,
        Some(setting) => setting,
    };
    if let Some(name) = setting.strip_prefix('$')
        && !name.starts_with('{')
    {
        return variable(name);
    }
    let setting = match setting.strip_prefix("~/") {
        Some(rest) => local.home.join(rest).to_string_lossy().into_owned(),
        None => setting.to_owned(),
    };
    let expanded = expand(&setting, tokens);
    let mut path = String::new();
    let mut rest = &*expanded;
    while let Some((before, after)) = rest.split_once("${") {
        let (name, after) = after.split_once('}')?;
        path.push_str(before);
        path.push_str(&variable(name)?.to_string_lossy());
        rest = after;
    }
    path.push_str(rest);
    Some(path.into())
}

#[cfg(unix)]
fn user_id() -> Option<String> {
    Some(rustix::process::getuid().as_raw().to_string())
}

#[cfg(not(unix))]
fn user_id() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn local(config: &str) -> (TempDir, Local) {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        fs::write(home.path().join(".ssh/config"), config).unwrap();
        let local = Local {
            home: home.path().to_owned(),
            user: "me".to_owned(),
            agent: Some("/run/agent".into()),
        };
        (home, local)
    }

    fn to(host: &str, user: Option<&str>) -> Ssh {
        Ssh {
            host: host.to_owned(),
            user: user.map(str::to_owned),
            port: None,
            sign_in: SshSignIn::Config,
        }
    }

    fn addresses(config: &str, host: &str) -> Vec<String> {
        let (_home, local) = local(config);
        let route = route(&local, &to(host, None)).unwrap();
        let hops = route.hops.iter();
        route
            .command
            .into_iter()
            .chain(hops.map(|hop| format!("{}@{}:{}", hop.user, hop.host, hop.port)))
            .collect()
    }

    #[test]
    fn follows_the_jumps_of_the_first_jump_only() {
        let config = "Host target\n  ProxyJump one,ops@two:23\nHost one\n  HostName 10.0.0.1\n  \
                      ProxyJump zero\nHost two\n  User ignored\n  ProxyJump unused\n";

        assert_eq!(
            addresses(config, "target"),
            ["me@zero:22", "me@10.0.0.1:22", "ops@two:23", "me@target:22"]
        );
    }

    #[test]
    fn a_jump_for_every_host_does_not_apply_to_itself() {
        let config = "Host *\n  ProxyJump gate\n";

        assert_eq!(addresses(config, "db"), ["me@gate:22", "me@db:22"]);
        assert_eq!(addresses(config, "gate"), ["me@gate:22"]);
    }

    #[test]
    fn hosts_that_jump_through_each_other_do_not_loop_forever() {
        let config = "Host a\n  ProxyJump b\nHost b\n  ProxyJump a\n";

        assert_eq!(addresses(config, "a"), ["me@a:22", "me@b:22", "me@a:22"]);
    }

    #[test]
    fn only_the_first_stop_runs_its_command() {
        let config = "Host target\n  ProxyJump gate,late\nHost gate late\n  HostName %h.corp\n  \
                      Port 23\n  User ops\n  ProxyCommand nc %h %p %r %n %%h\n";

        assert_eq!(
            addresses(config, "target"),
            [
                "nc gate.corp 23 ops gate %h",
                "ops@gate.corp:23",
                "ops@late.corp:23",
                "me@target:22"
            ]
        );
    }

    #[test]
    fn a_name_never_reaches_the_shell_as_code() {
        let (_home, local) = local("Host *\n  ProxyCommand nc %h %p\n");
        let refused = |host, user| route(&local, &to(host, user)).err();

        for host in [
            "$(id)",
            "a;id",
            "a b",
            "`id`",
            "-oProxyCommand=id",
            "a|b",
            "a\nb",
        ] {
            assert_eq!(refused(host, None), Some(Error::InvalidName), "{host}");
        }
        assert_eq!(refused("db-1.corp", None), None);
        assert_eq!(refused("fe80::1", None), None);
        assert_eq!(refused("db", Some("CORP\\me")), None);
    }

    #[test]
    fn picks_the_agent_of_the_host() {
        let folder = env!("CARGO_MANIFEST_DIR");
        let (home, local) = local("");
        let tokens = [('d', "/home/me"), ('r', "ops")];
        let pick = |setting| agent(&local, setting, &tokens);
        let path = |path: &str| Some(PathBuf::from(path));

        assert_eq!(pick(None), path("/run/agent"));
        assert_eq!(pick(Some("SSH_AUTH_SOCK")), path("/run/agent"));
        assert_eq!(pick(Some("$SSH_AUTH_SOCK")), path("/run/agent"));
        assert_eq!(pick(Some("None")), None);
        assert_eq!(pick(Some("$CARGO_MANIFEST_DIR")), path(folder));
        assert_eq!(pick(Some("$IG_TEST_MISSING")), None);
        assert_eq!(
            pick(Some("~/a b/%r.sock")),
            Some(home.path().join("a b/ops.sock"))
        );
        assert_eq!(
            pick(Some("${CARGO_MANIFEST_DIR}/%r")),
            path(&format!("{folder}/ops"))
        );
        assert_eq!(pick(Some("${IG_TEST_MISSING}/a")), None);
    }
}
