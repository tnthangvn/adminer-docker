use std::fs;
use std::path::{Path, PathBuf};

use glob::{MatchOptions, Pattern, glob_with};

use crate::SshHost;
use crate::pattern::list_matches;

struct Rule {
    scopes: Vec<Vec<String>>,
    keyword: String,
    args: Vec<String>,
}

pub struct Config {
    rules: Vec<Rule>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    pub hostname: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_files: Vec<String>,
    pub identities_only: bool,
    pub proxy_jump: Vec<Jump>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jump {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

impl Config {
    pub fn read(home: &Path) -> Self {
        let mut rules = Vec::new();
        let file = home.join(".ssh").join("config");
        collect(home, file, &[], &mut Vec::new(), &mut rules);
        Self { rules }
    }

    pub fn hosts(&self) -> Vec<SshHost> {
        let mut hosts: Vec<SshHost> = Vec::new();
        for rule in self.rules.iter().filter(|rule| rule.keyword == "host") {
            for alias in &rule.args {
                if alias.contains(['*', '?', '!'])
                    || !rule.applies_to(alias)
                    || hosts.iter().any(|host| host.alias == *alias)
                {
                    continue;
                }
                let settings = self.resolve(alias);
                hosts.push(SshHost {
                    alias: alias.clone(),
                    user: settings.user,
                    port: settings.port,
                    hostname: settings.hostname,
                });
            }
        }
        hosts
    }

    pub fn resolve(&self, alias: &str) -> Settings {
        let first = |keyword| self.values(alias, keyword).next();
        Settings {
            hostname: first("hostname")
                .map(|name| expand(name, &[('h', alias)]))
                .unwrap_or_else(|| alias.to_owned())
                .to_ascii_lowercase(),
            user: first("user").map(str::to_owned),
            port: first("port").and_then(|port| port.parse().ok()),
            identity_files: self
                .values(alias, "identityfile")
                .filter(|file| !file.eq_ignore_ascii_case("none"))
                .map(str::to_owned)
                .collect(),
            identities_only: first("identitiesonly")
                .is_some_and(|value| ["yes", "true"].contains(&value)),
            proxy_jump: first("proxyjump")
                .filter(|value| !value.eq_ignore_ascii_case("none"))
                .map(|value| value.split(',').map(Jump::parse).collect::<Vec<_>>())
                .filter(|jumps| jumps.iter().all(|jump| jump.host != alias))
                .unwrap_or_default(),
        }
    }

    fn values(&self, alias: &str, keyword: &str) -> impl Iterator<Item = &str> {
        self.rules
            .iter()
            .filter(move |rule| rule.keyword == keyword && rule.applies_to(alias))
            .map(|rule| rule.args[0].as_str())
    }
}

impl Rule {
    fn applies_to(&self, alias: &str) -> bool {
        self.scopes
            .iter()
            .all(|patterns| list_matches(patterns, alias))
    }
}

impl Jump {
    fn parse(text: &str) -> Self {
        let text = text.trim();
        let text = text.strip_prefix("ssh://").unwrap_or(text);
        let (user, address) = match text.rsplit_once('@') {
            Some((user, address)) => (Some(user.to_owned()), address),
            None => (None, text),
        };
        let (host, port) = match address.strip_prefix('[').and_then(|a| a.split_once(']')) {
            Some((host, rest)) => (host, rest.strip_prefix(':')),
            None => match address.split_once(':') {
                Some((host, port)) if !port.contains(':') => (host, Some(port)),
                _ => (address, None),
            },
        };
        Self {
            user,
            host: host.to_owned(),
            port: port.and_then(|port| port.parse().ok()),
        }
    }
}

pub fn anchor(home: &str, path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{home}/{rest}"),
        None if Path::new(path).is_absolute() => path.to_owned(),
        None => format!("{home}/.ssh/{path}"),
    }
}

pub fn expand(text: &str, tokens: &[(char, &str)]) -> String {
    let mut expanded = String::new();
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char != '%' {
            expanded.push(char);
            continue;
        }
        let token = chars.next().unwrap_or('%');
        match tokens.iter().find(|(name, _)| *name == token) {
            Some((_, value)) => expanded.push_str(value),
            None if token == '%' => expanded.push('%'),
            None => expanded.extend(['%', token]),
        }
    }
    expanded
}

fn collect(
    home: &Path,
    file: PathBuf,
    scopes: &[Vec<String>],
    reading: &mut Vec<PathBuf>,
    rules: &mut Vec<Rule>,
) {
    if reading.contains(&file) {
        return;
    }
    let Ok(bytes) = fs::read(&file) else {
        return;
    };
    reading.push(file);
    let mut active = scopes.to_vec();
    for line in String::from_utf8_lossy(&bytes).lines() {
        let Some((keyword, args)) = directive(line) else {
            continue;
        };
        if keyword == "include" {
            for included in args.iter().flat_map(|path| included_files(home, path)) {
                collect(home, included, &active, reading, rules);
            }
            continue;
        }
        if keyword == "host" || keyword == "match" {
            active.truncate(scopes.len());
            active.push(match keyword.as_str() {
                "host" => args.clone(),
                _ if args == ["all"] => vec!["*".to_owned()],
                _ => Vec::new(),
            });
        }
        rules.push(Rule {
            scopes: active.clone(),
            keyword,
            args,
        });
    }
    reading.pop();
}

fn included_files(home: &Path, path: &str) -> Vec<PathBuf> {
    let options = MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: true,
    };
    let pattern = anchor(&Pattern::escape(&home.to_string_lossy()), path);
    glob_with(&pattern, options)
        .map(|files| files.flatten().collect())
        .unwrap_or_default()
}

fn directive(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (keyword, rest) = line.split_at(line.find(|c: char| c.is_whitespace() || c == '=')?);
    let rest = rest.trim_start();
    let args = words(rest.strip_prefix('=').unwrap_or(rest));
    (!args.is_empty()).then(|| (keyword.to_ascii_lowercase(), args))
}

fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        match (quote, char) {
            (Some(open), _) if char == open => quote = None,
            (None, '"' | '\'') => {
                quote = Some(char);
                word.get_or_insert_default();
            }
            (None, '#') if word.is_none() => break,
            (None, _) if char.is_whitespace() => words.extend(word.take()),
            _ => {
                let escaped = (char == '\\')
                    .then(|| chars.next_if(|next| matches!(next, '"' | '\'' | '\\' | ' ')))
                    .flatten();
                word.get_or_insert_default().push(escaped.unwrap_or(char));
            }
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn home(files: &[(&str, &str)]) -> TempDir {
        let home = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let file = home.path().join(".ssh").join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        home
    }

    fn config(text: &str) -> Config {
        Config::read(home(&[("config", text)]).path())
    }

    fn aliases(config: &Config) -> Vec<String> {
        config.hosts().into_iter().map(|host| host.alias).collect()
    }

    fn jump(user: Option<&str>, host: &str, port: Option<u16>) -> Jump {
        Jump {
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
        }
    }

    #[test]
    fn a_missing_config_leaves_the_host_as_typed() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::read(home.path());

        assert_eq!(config.hosts(), []);
        assert_eq!(
            config.resolve("Db.Example.com"),
            Settings {
                hostname: "db.example.com".to_owned(),
                user: None,
                port: None,
                identity_files: vec![],
                identities_only: false,
                proxy_jump: vec![],
            }
        );
    }

    #[test]
    fn the_first_value_wins_and_identity_files_add_up() {
        let config = config(
            "Host prod\n  HostName = 10.0.0.%h\n  USER \"deploy user\" # note\n  Port=2222\n  \
             IdentityFile ~/.ssh/one\n  IdentitiesOnly yes\n\n# Host commented\nHost *\n  \
             User nobody\n\tIdentityFile two\\ words\n",
        );

        let settings = config.resolve("prod");
        assert_eq!(settings.hostname, "10.0.0.prod");
        assert_eq!(settings.user.as_deref(), Some("deploy user"));
        assert_eq!(settings.port, Some(2222));
        assert_eq!(settings.identity_files, ["~/.ssh/one", "two words"]);
        assert!(settings.identities_only);
        assert_eq!(config.resolve("other").user.as_deref(), Some("nobody"));
        assert_eq!(aliases(&config), ["prod"]);
    }

    #[test]
    fn a_negated_pattern_excludes_a_host() {
        let config = config(
            "Host *.lan !old.lan web\n  User lan\nMatch exec true\n  User never\nMatch all\n  Port 23\n",
        );

        assert_eq!(config.resolve("new.lan").user.as_deref(), Some("lan"));
        assert_eq!(config.resolve("old.lan").user, None);
        assert_eq!(config.resolve("old.lan").port, Some(23));
        assert_eq!(aliases(&config), ["web"]);
    }

    #[test]
    fn includes_follow_globs_and_subdirectories() {
        let home = home(&[
            ("config", "Include work/*/config missing\nHost last\n"),
            ("work/b/config", "Host b\n  HostName b.example.com\n"),
            ("work/a/config", "Host a a2\nInclude ~/.ssh/shared\n"),
            ("work/.hidden/config", "Host hidden\n"),
            ("shared", "User shared\nInclude config\n"),
        ]);
        let config = Config::read(home.path());

        assert_eq!(aliases(&config), ["a", "a2", "b", "last"]);
        assert_eq!(config.resolve("a2").user.as_deref(), Some("shared"));
        assert_eq!(config.resolve("b").user, None);
        assert_eq!(config.resolve("b").hostname, "b.example.com");
    }

    #[test]
    fn an_include_inside_a_host_only_applies_to_that_host() {
        let home = home(&[
            ("config", "Host prod-*\n  Include extra\nHost *\n  Port 1\n"),
            ("extra", "User scoped\nHost prod-a dev\n  Port 2\n"),
        ]);
        let config = Config::read(home.path());

        assert_eq!(config.resolve("prod-a").user.as_deref(), Some("scoped"));
        assert_eq!(config.resolve("prod-a").port, Some(2));
        assert_eq!(config.resolve("dev").user, None);
        assert_eq!(config.resolve("dev").port, Some(1));
        assert_eq!(aliases(&config), ["prod-a"]);
    }

    #[test]
    fn reads_every_proxy_jump_form() {
        let config = config(
            "Host none\n  ProxyJump none\nHost *\n  ProxyJump one,me@two:2200,ssh://[::1]:23,fe80::1\n",
        );

        assert_eq!(config.resolve("none").proxy_jump, []);
        assert_eq!(config.resolve("one").proxy_jump, []);
        assert_eq!(
            config.resolve("target").proxy_jump,
            [
                jump(None, "one", None),
                jump(Some("me"), "two", Some(2200)),
                jump(None, "::1", Some(23)),
                jump(None, "fe80::1", None),
            ]
        );
    }
}
