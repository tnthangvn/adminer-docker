use std::borrow::Cow;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use ring::hmac;
use russh::Preferred;
use russh::keys::ssh_key::known_hosts::{Entry, HostPatterns, Marker};
use russh::keys::{Algorithm, PublicKey};

use crate::Error;
use crate::pattern::list_matches;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Known,
    Unknown,
    Changed,
}

#[derive(Clone)]
pub struct KnownHosts {
    file: PathBuf,
}

impl KnownHosts {
    pub fn new(home: &Path) -> Self {
        Self {
            file: home.join(".ssh").join("known_hosts"),
        }
    }

    pub fn check(&self, host: &str, port: u16, key: &PublicKey) -> Result<Verdict, Error> {
        let entries = self.entries(host, port)?;
        let (revoked, trusted): (Vec<_>, Vec<_>) = entries
            .iter()
            .partition(|entry| entry.marker() == Some(&Marker::Revoked));
        let is_key = |entry: &&Entry| entry.public_key().key_data() == key.key_data();
        Ok(if revoked.iter().any(is_key) {
            Verdict::Changed
        } else if trusted.iter().any(is_key) {
            Verdict::Known
        } else if trusted.is_empty() {
            Verdict::Unknown
        } else {
            Verdict::Changed
        })
    }

    pub fn preferred(&self, host: &str, port: u16) -> Result<Preferred, Error> {
        let entries = self.entries(host, port)?;
        let is_recorded = |algorithm: &Algorithm| {
            entries.iter().any(|entry| {
                let recorded = entry.public_key().algorithm();
                recorded == *algorithm || (recorded.is_rsa() && algorithm.clone().is_rsa())
            })
        };
        let mut algorithms = Preferred::DEFAULT.key.into_owned();
        algorithms.sort_by_key(|algorithm| !is_recorded(algorithm));
        Ok(Preferred {
            key: Cow::Owned(algorithms),
            ..Preferred::DEFAULT
        })
    }

    pub fn add(&self, host: &str, port: u16, key: &PublicKey) -> Result<(), Error> {
        self.append(host, port, key)
            .map_err(|_| Error::KnownHostsUnavailable)
    }

    fn append(&self, host: &str, port: u16, key: &PublicKey) -> io::Result<()> {
        if let Some(directory) = self.file.parent() {
            create_private_directory(directory)?;
        }
        let key = key.to_openssh().map_err(io::Error::other)?;
        let mut line = format!("{} {}\n", recorded_name(host, port), key.trim_end());
        if self.read()?.last().is_some_and(|byte| *byte != b'\n') {
            line.insert(0, '\n');
        }
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&self.file)?.write_all(line.as_bytes())
    }

    fn entries(&self, host: &str, port: u16) -> Result<Vec<Entry>, Error> {
        let name = recorded_name(host, port);
        let bytes = self.read().map_err(|_| Error::KnownHostsUnavailable)?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .filter_map(|line| line.parse::<Entry>().ok())
            .filter(|entry| entry.marker() != Some(&Marker::CertAuthority))
            .filter(|entry| names_host(entry.host_patterns(), &name))
            .collect())
    }

    fn read(&self) -> io::Result<Vec<u8>> {
        match fs::read(&self.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            read => read,
        }
    }
}

fn create_private_directory(directory: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

fn recorded_name(host: &str, port: u16) -> String {
    match port {
        22 => host.to_owned(),
        _ => format!("[{host}]:{port}"),
    }
}

fn names_host(patterns: &HostPatterns, name: &str) -> bool {
    match patterns {
        HostPatterns::Patterns(patterns) => list_matches(patterns, name),
        HostPatterns::HashedName { salt, hash } => {
            let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, salt);
            hmac::verify(&key, name.as_bytes(), hash).is_ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const ONE: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";
    const TWO: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const ECDSA: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBHwf2HMM5TRXvo2SQJjsNkiDD5KqiiNjrGVv3UUh+mMT5RHxiRtOnlqvjhQtBq0VpmpCV/PwUdhOig4vkbqAcEc=";

    fn key(text: &str) -> PublicKey {
        text.parse().unwrap()
    }

    fn known(text: &str) -> (TempDir, KnownHosts) {
        let home = tempfile::tempdir().unwrap();
        let known_hosts = KnownHosts::new(home.path());
        fs::create_dir(home.path().join(".ssh")).unwrap();
        fs::write(&known_hosts.file, text).unwrap();
        (home, known_hosts)
    }

    #[test]
    fn tells_known_unknown_and_changed_hosts_apart() {
        let (_home, hosts) = known(&format!(
            "# plain {TWO}\nnot a line\n\nplain,10.0.0.1 {ONE} comment\n[plain]:2222 {TWO}\n*.lan,!old.lan {ONE}\n"
        ));
        let check = |host, port, text| hosts.check(host, port, &key(text)).unwrap();

        assert_eq!(check("plain", 22, ONE), Verdict::Known);
        assert_eq!(check("10.0.0.1", 22, ONE), Verdict::Known);
        assert_eq!(check("plain", 22, TWO), Verdict::Changed);
        assert_eq!(check("plain", 22, ECDSA), Verdict::Changed);
        assert_eq!(check("plain", 2222, TWO), Verdict::Known);
        assert_eq!(check("plain", 2222, ONE), Verdict::Changed);
        assert_eq!(check("plain", 23, ONE), Verdict::Unknown);
        assert_eq!(check("new.lan", 22, ONE), Verdict::Known);
        assert_eq!(check("old.lan", 22, ONE), Verdict::Unknown);
    }

    #[test]
    fn reads_hashed_lines() {
        let (_home, hosts) = known(&format!(
            "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= {ONE}\n"
        ));

        let check = |host, text| hosts.check(host, 22, &key(text)).unwrap();
        assert_eq!(check("example.com", ONE), Verdict::Known);
        assert_eq!(check("example.com", TWO), Verdict::Changed);
        assert_eq!(check("example.org", ONE), Verdict::Unknown);
    }

    #[test]
    fn a_revoked_key_is_never_trusted() {
        let (_home, hosts) = known(&format!(
            "@revoked * {ONE}\n@cert-authority * {TWO}\nhost {ONE}\n"
        ));

        let check = |host, text| hosts.check(host, 22, &key(text)).unwrap();
        assert_eq!(check("host", ONE), Verdict::Changed);
        assert_eq!(check("other", ONE), Verdict::Changed);
        assert_eq!(check("other", TWO), Verdict::Unknown);
    }

    #[test]
    fn asks_first_for_the_kind_of_key_on_record() {
        let (_home, hosts) = known(&format!("host {ECDSA}\n"));

        let first = |host| hosts.preferred(host, 22).unwrap().key[0].clone();
        assert_eq!(first("host"), key(ECDSA).algorithm());
        assert_eq!(first("other"), Algorithm::Ed25519);
    }

    #[test]
    fn adds_a_host_without_joining_it_to_the_last_line() {
        let (_home, hosts) = known(&format!("other {ONE}"));
        hosts.add("host", 2222, &key(TWO)).unwrap();

        assert_eq!(
            fs::read_to_string(&hosts.file).unwrap(),
            format!("other {ONE}\n[host]:2222 {TWO}\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn creates_a_private_file() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir().unwrap();
        let hosts = KnownHosts::new(home.path());
        hosts.add("host", 22, &key(ONE)).unwrap();

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&hosts.file), 0o600);
        assert_eq!(mode(hosts.file.parent().unwrap()), 0o700);
        assert_eq!(hosts.check("host", 22, &key(ONE)), Ok(Verdict::Known));
    }
}
