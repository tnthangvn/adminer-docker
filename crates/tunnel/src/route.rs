use std::path::Path;

use crate::auth::{Identity, SignIn};
use crate::config::{Config, Jump, anchor, expand};
use crate::{Error, Local, Ssh, SshSignIn};

const DEFAULT_KEYS: [&str; 3] = ["id_rsa", "id_ecdsa", "id_ed25519"];

pub struct Hop {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub sign_in: SignIn,
}

pub fn route(local: &Local, ssh: &Ssh) -> Result<Vec<Hop>, Error> {
    let config = Config::read(&local.home);
    let mut jumps = Vec::new();
    let mut seen = vec![ssh.host.clone()];
    expand_jumps(
        &config,
        config.resolve(&ssh.host).proxy_jump,
        &mut seen,
        &mut jumps,
    );
    let target = Jump {
        user: ssh.user.clone(),
        host: ssh.host.clone(),
        port: ssh.port,
    };
    let mut hops = jumps
        .iter()
        .map(|jump| hop(local, &config, jump, &ssh.sign_in, false))
        .collect::<Result<Vec<_>, _>>()?;
    hops.push(hop(local, &config, &target, &ssh.sign_in, true)?);
    Ok(hops)
}

fn expand_jumps(config: &Config, via: Vec<Jump>, seen: &mut Vec<String>, jumps: &mut Vec<Jump>) {
    if let Some(first) = via.first()
        && !seen.contains(&first.host)
    {
        seen.push(first.host.clone());
        expand_jumps(config, config.resolve(&first.host).proxy_jump, seen, jumps);
    }
    jumps.extend(via);
}

fn hop(
    local: &Local,
    config: &Config,
    jump: &Jump,
    chosen: &SshSignIn,
    is_target: bool,
) -> Result<Hop, Error> {
    let settings = config.resolve(&jump.host);
    let port = jump.port.or(settings.port).unwrap_or(22);
    let user = jump
        .user
        .clone()
        .or(settings.user)
        .unwrap_or_else(|| local.user.clone());
    let home = local.home.to_string_lossy();
    let (chosen_path, passphrase) = match chosen {
        SshSignIn::Key { path, passphrase } => (
            Some(anchor(&home, path)),
            passphrase.as_deref().filter(|text| !text.is_empty()),
        ),
        _ => (None, None),
    };

    let sign_in = match (chosen, &chosen_path) {
        (SshSignIn::Password { password }, _) if is_target => SignIn::Password(password.clone()),
        (_, Some(path)) if is_target => SignIn::Keys {
            identities: vec![Identity::load(Path::new(path), passphrase)?],
            identities_only: true,
            agent: local.agent.clone(),
        },
        _ => {
            let files = if settings.identity_files.is_empty() {
                DEFAULT_KEYS.map(str::to_owned).to_vec()
            } else {
                settings.identity_files
            };
            let port = port.to_string();
            let tokens = [
                ('d', &*home),
                ('h', &settings.hostname),
                ('n', &jump.host),
                ('p', &port),
                ('r', &user),
                ('u', &local.user),
            ];
            let identities = files
                .iter()
                .map(|file| anchor(&home, &expand(file, &tokens)))
                .filter_map(|path| {
                    let passphrase = passphrase.filter(|_| chosen_path.as_ref() == Some(&path));
                    Identity::load(Path::new(&path), passphrase).ok()
                })
                .collect();
            SignIn::Keys {
                identities,
                identities_only: settings.identities_only,
                agent: local.agent.clone(),
            }
        }
    };
    Ok(Hop {
        host: settings.hostname,
        port,
        user,
        sign_in,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn addresses(config: &str, host: &str) -> Vec<String> {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        fs::write(home.path().join(".ssh/config"), config).unwrap();
        let local = Local {
            home: home.path().to_owned(),
            user: "me".to_owned(),
            agent: None,
        };
        let ssh = Ssh {
            host: host.to_owned(),
            user: None,
            port: None,
            sign_in: SshSignIn::Config,
        };
        route(&local, &ssh)
            .unwrap()
            .iter()
            .map(|hop| format!("{}@{}:{}", hop.user, hop.host, hop.port))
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
}
