use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use glob::{MatchOptions, Pattern, glob_with};

use crate::pattern::list_matches;
use crate::{Local, SshHost};

static REPORTED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub struct Config {
    lines: Vec<Line>,
    local_user: String,
}

enum Line {
    Block(Condition),
    Include(Vec<Line>),
    Setting {
        keyword: String,
        args: Vec<String>,
        text: String,
    },
}

enum Condition {
    Host(Vec<String>),
    Match(Vec<Criterion>),
    Unsupported,
}

struct Criterion {
    subject: Subject,
    is_negated: bool,
    patterns: Vec<String>,
}

#[derive(Clone, Copy)]
enum Subject {
    Host,
    OriginalHost,
    User,
    LocalUser,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    pub hostname: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_files: Vec<String>,
    pub identities_only: bool,
    pub identity_agent: Option<String>,
    pub proxy: Proxy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proxy {
    Direct,
    Jump(Vec<Jump>),
    Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jump {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

struct Lookup<'a> {
    alias: &'a str,
    local_user: &'a str,
    is_named: bool,
    hostname: Option<String>,
    user: Option<String>,
    port: Option<String>,
    identity_files: Vec<String>,
    identities_only: Option<String>,
    identity_agent: Option<String>,
    is_jump_off: bool,
    proxy: Option<Proxy>,
}

impl Config {
    pub fn read(local: &Local) -> Self {
        let (config, skipped) = Self::parse(local);
        report(&skipped);
        config
    }

    fn parse(local: &Local) -> (Self, Vec<String>) {
        let mut skipped = Vec::new();
        let file = local.home.join(".ssh").join("config");
        let lines = collect(&local.home, file, &mut Vec::new(), &mut skipped);
        let config = Self {
            lines,
            local_user: local.user.clone(),
        };
        (config, skipped)
    }

    pub fn hosts(&self) -> Vec<SshHost> {
        let mut aliases = Vec::new();
        collect_aliases(&self.lines, &mut aliases);
        let mut seen = HashSet::new();
        aliases
            .into_iter()
            .filter(|alias| seen.insert(*alias))
            .filter_map(|alias| {
                let lookup = self.look_up(alias, None);
                let is_named = lookup.is_named;
                let settings = lookup.finish();
                is_named.then(|| SshHost {
                    alias: alias.to_owned(),
                    user: settings.user,
                    port: settings.port,
                    hostname: settings.hostname,
                })
            })
            .collect()
    }

    pub fn resolve(&self, alias: &str, user: Option<&str>) -> Settings {
        self.look_up(alias, user).finish()
    }

    fn look_up<'a>(&'a self, alias: &'a str, user: Option<&str>) -> Lookup<'a> {
        let mut lookup = Lookup {
            alias,
            local_user: &self.local_user,
            is_named: false,
            hostname: None,
            user: user.map(str::to_owned),
            port: None,
            identity_files: Vec::new(),
            identities_only: None,
            identity_agent: None,
            is_jump_off: false,
            proxy: None,
        };
        lookup.follow(&self.lines);
        lookup
    }
}

impl Lookup<'_> {
    fn follow(&mut self, lines: &[Line]) {
        let mut is_active = true;
        for line in lines {
            match line {
                Line::Block(condition) => is_active = self.meets(condition),
                Line::Include(lines) if is_active => self.follow(lines),
                Line::Setting {
                    keyword,
                    args,
                    text,
                } if is_active => self.set(keyword, args, text),
                _ => {}
            }
        }
    }

    fn meets(&mut self, condition: &Condition) -> bool {
        match condition {
            Condition::Host(patterns) => {
                let applies = list_matches(patterns, self.alias);
                self.is_named |= applies && patterns.iter().any(|name| name == self.alias);
                applies
            }
            Condition::Match(criteria) => criteria.iter().all(|criterion| {
                let subject = match criterion.subject {
                    Subject::Host => self.hostname().to_lowercase(),
                    Subject::OriginalHost => self.alias.to_lowercase(),
                    Subject::User => self
                        .user
                        .clone()
                        .unwrap_or_else(|| self.local_user.to_owned()),
                    Subject::LocalUser => self.local_user.to_owned(),
                };
                list_matches(&criterion.patterns, &subject) != criterion.is_negated
            }),
            Condition::Unsupported => false,
        }
    }

    fn set(&mut self, keyword: &str, args: &[String], text: &str) {
        let first = || args[0].clone();
        match keyword {
            "hostname" => _ = self.hostname.get_or_insert_with(first),
            "user" => _ = self.user.get_or_insert_with(first),
            "port" => _ = self.port.get_or_insert_with(first),
            "identityfile" if !is_none(&args[0]) => self.identity_files.push(first()),
            "identitiesonly" => _ = self.identities_only.get_or_insert_with(first),
            "identityagent" => _ = self.identity_agent.get_or_insert_with(first),
            "proxyjump" if self.proxy.is_none() && !self.is_jump_off => {
                if is_none(&args[0]) {
                    self.is_jump_off = true;
                } else {
                    let jumps = args[0].split(',').map(Jump::parse).collect();
                    self.proxy = Some(Proxy::Jump(jumps));
                }
            }
            "proxycommand" => {
                _ = self.proxy.get_or_insert_with(|| match text {
                    none if is_none(none) => Proxy::Direct,
                    command => Proxy::Command(command.to_owned()),
                });
            }
            _ => {}
        }
    }

    fn hostname(&self) -> String {
        match &self.hostname {
            Some(name) => expand(name, &[('h', self.alias)]),
            None => self.alias.to_owned(),
        }
    }

    fn finish(self) -> Settings {
        let jumps_to_itself = |jumps: &[Jump]| jumps.iter().any(|jump| jump.host == self.alias);
        Settings {
            hostname: self.hostname().to_ascii_lowercase(),
            port: self.port.and_then(|port| port.parse().ok()),
            user: self.user,
            identity_files: self.identity_files,
            identities_only: self
                .identities_only
                .is_some_and(|value| ["yes", "true"].contains(&&*value)),
            identity_agent: self.identity_agent,
            proxy: match self.proxy {
                Some(Proxy::Jump(jumps)) if jumps_to_itself(&jumps) => Proxy::Direct,
                proxy => proxy.unwrap_or(Proxy::Direct),
            },
        }
    }
}

impl Condition {
    fn from_match(args: &[String]) -> Result<Self, &str> {
        if let [all] = args
            && all.eq_ignore_ascii_case("all")
        {
            return Ok(Self::Match(Vec::new()));
        }
        let mut criteria = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (&**arg, None),
            };
            let (subject, is_negated) = match name.strip_prefix('!') {
                Some(name) => (name, true),
                None => (name, false),
            };
            let subject = match &*subject.to_ascii_lowercase() {
                "host" => Subject::Host,
                "originalhost" => Subject::OriginalHost,
                "user" => Subject::User,
                "localuser" => Subject::LocalUser,
                _ => return Err(name),
            };
            let value = value.or_else(|| args.next().map(|value| &**value));
            let ignores_case = matches!(subject, Subject::Host | Subject::OriginalHost);
            criteria.push(Criterion {
                subject,
                is_negated,
                patterns: value
                    .ok_or(name)?
                    .split(',')
                    .map(|pattern| match ignores_case {
                        true => pattern.to_lowercase(),
                        false => pattern.to_owned(),
                    })
                    .collect(),
            });
        }
        Ok(Self::Match(criteria))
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

fn is_none(value: &str) -> bool {
    value.eq_ignore_ascii_case("none")
}

fn report(skipped: &[String]) {
    let mut reported = REPORTED.lock().unwrap_or_else(PoisonError::into_inner);
    let reported = reported.get_or_insert_default();
    for warning in skipped {
        if reported.insert(warning.clone()) {
            eprintln!("{warning}");
        }
    }
}

fn collect(
    home: &Path,
    file: PathBuf,
    reading: &mut Vec<PathBuf>,
    skipped: &mut Vec<String>,
) -> Vec<Line> {
    if reading.contains(&file) {
        return Vec::new();
    }
    let Ok(bytes) = fs::read(&file) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    reading.push(file.clone());
    for (index, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
        let Some((keyword, text)) = directive(line) else {
            continue;
        };
        let args = words(text);
        if args.is_empty() {
            continue;
        }
        lines.push(match keyword.as_str() {
            "include" => Line::Include(
                args.iter()
                    .flat_map(|path| included_files(home, path))
                    .flat_map(|included| collect(home, included, reading, skipped))
                    .collect(),
            ),
            "host" => Line::Block(Condition::Host(args)),
            "match" => Line::Block(Condition::from_match(&args).unwrap_or_else(|name| {
                skipped.push(format!(
                    "{}:{}: \"Match {name}\" is not supported, the block is ignored",
                    file.display(),
                    index + 1
                ));
                Condition::Unsupported
            })),
            _ => Line::Setting {
                keyword,
                args,
                text: text.to_owned(),
            },
        });
    }
    reading.pop();
    lines
}

fn collect_aliases<'a>(lines: &'a [Line], aliases: &mut Vec<&'a str>) {
    for line in lines {
        match line {
            Line::Block(Condition::Host(names)) => aliases.extend(
                names
                    .iter()
                    .filter(|name| !name.contains(['*', '?', '!']))
                    .map(String::as_str),
            ),
            Line::Include(lines) => collect_aliases(lines, aliases),
            _ => {}
        }
    }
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

fn directive(line: &str) -> Option<(String, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (keyword, rest) = line.split_at(line.find(|c: char| c.is_whitespace() || c == '=')?);
    let rest = rest.trim_start();
    let text = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    Some((keyword.to_ascii_lowercase(), text))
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

    fn parse(home: &TempDir) -> (Config, Vec<String>) {
        Config::parse(&Local {
            home: home.path().to_owned(),
            user: "me".to_owned(),
            agent: None,
        })
    }

    fn read(home: &TempDir) -> Config {
        parse(home).0
    }

    fn config(text: &str) -> Config {
        read(&home(&[("config", text)]))
    }

    fn user(config: &Config, alias: &str) -> Option<String> {
        config.resolve(alias, None).user
    }

    fn port(config: &Config, alias: &str, user: Option<&str>) -> Option<u16> {
        config.resolve(alias, user).port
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
        let config = read(&home);

        assert_eq!(config.hosts(), []);
        assert_eq!(
            config.resolve("Db.Example.com", None),
            Settings {
                hostname: "db.example.com".to_owned(),
                user: None,
                port: None,
                identity_files: vec![],
                identities_only: false,
                identity_agent: None,
                proxy: Proxy::Direct,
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

        let settings = config.resolve("prod", None);
        assert_eq!(settings.hostname, "10.0.0.prod");
        assert_eq!(settings.user.as_deref(), Some("deploy user"));
        assert_eq!(settings.port, Some(2222));
        assert_eq!(settings.identity_files, ["~/.ssh/one", "two words"]);
        assert!(settings.identities_only);
        assert_eq!(
            config.resolve("other", None).user.as_deref(),
            Some("nobody")
        );
        assert_eq!(aliases(&config), ["prod"]);
    }

    #[test]
    fn a_negated_pattern_excludes_a_host() {
        let config = config(
            "Host *.lan !old.lan web\n  User lan\nMatch exec true\n  User never\nMatch all\n  Port 23\n",
        );

        assert_eq!(config.resolve("new.lan", None).user.as_deref(), Some("lan"));
        assert_eq!(config.resolve("old.lan", None).user, None);
        assert_eq!(config.resolve("old.lan", None).port, Some(23));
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
        let config = read(&home);

        assert_eq!(aliases(&config), ["a", "a2", "b", "last"]);
        assert_eq!(config.resolve("a2", None).user.as_deref(), Some("shared"));
        assert_eq!(config.resolve("b", None).user, None);
        assert_eq!(config.resolve("b", None).hostname, "b.example.com");
    }

    #[test]
    fn an_include_inside_a_host_only_applies_to_that_host() {
        let home = home(&[
            ("config", "Host prod-*\n  Include extra\nHost *\n  Port 1\n"),
            ("extra", "User scoped\nHost prod-a dev\n  Port 2\n"),
        ]);
        let config = read(&home);

        assert_eq!(
            config.resolve("prod-a", None).user.as_deref(),
            Some("scoped")
        );
        assert_eq!(config.resolve("prod-a", None).port, Some(2));
        assert_eq!(config.resolve("dev", None).user, None);
        assert_eq!(config.resolve("dev", None).port, Some(1));
        assert_eq!(aliases(&config), ["prod-a"]);
    }

    #[test]
    fn reads_every_proxy_jump_form() {
        let config = config(
            "Host none\n  ProxyJump none\nHost *\n  ProxyJump one,me@two:2200,ssh://[::1]:23,fe80::1\n",
        );

        assert_eq!(config.resolve("none", None).proxy, Proxy::Direct);
        assert_eq!(config.resolve("one", None).proxy, Proxy::Direct);
        assert_eq!(
            config.resolve("target", None).proxy,
            Proxy::Jump(vec![
                jump(None, "one", None),
                jump(Some("me"), "two", Some(2200)),
                jump(None, "::1", Some(23)),
                jump(None, "fe80::1", None),
            ])
        );
    }

    #[test]
    fn the_first_of_proxy_jump_and_proxy_command_wins() {
        let config = config(
            "Host command\n  ProxyCommand = sh -c \"nc '%h' %p\" # 100%%\n\
             Host off\n  ProxyCommand None\nHost jump\n  ProxyJump gate\n\
             Host off-jump\n  ProxyJump none\nHost *\n  ProxyCommand nc %h %p\n  ProxyJump late\n",
        );
        let proxy = |alias| config.resolve(alias, None).proxy;
        let command = |text: &str| Proxy::Command(text.to_owned());

        assert_eq!(proxy("command"), command("sh -c \"nc '%h' %p\" # 100%%"));
        assert_eq!(proxy("off"), Proxy::Direct);
        assert_eq!(proxy("jump"), Proxy::Jump(vec![jump(None, "gate", None)]));
        assert_eq!(proxy("off-jump"), command("nc %h %p"));
        assert_eq!(proxy("other"), command("nc %h %p"));
    }

    #[test]
    fn match_compares_what_is_known_so_far() {
        let config = config(
            "Match host Web.corp\n  Port 1\nHost web\n  HostName %h.corp\n  User deploy\n\
             Match host *.CORP,!db.corp user deploy\n  Port 2\nMatch originalhost db !user root\n  Port 3\n\
             Match localuser=me !host web.corp user root\n  Port 4\nMatch localuser you\n  Port 5\n\
             Match all\n  Port 6\n",
        );

        assert_eq!(port(&config, "web", None), Some(2));
        assert_eq!(port(&config, "web.corp", None), Some(1));
        assert_eq!(port(&config, "web", Some("root")), Some(6));
        assert_eq!(port(&config, "db", None), Some(3));
        assert_eq!(port(&config, "db", Some("root")), Some(4));
        assert_eq!(port(&config, "other", None), Some(6));
    }

    #[test]
    fn an_unsupported_match_is_skipped_and_reported() {
        let home = home(&[
            (
                "config",
                "Match host web exec \"token secret\"\n  User exec\n  Include extra\n\
                 Match !final all\nUser final\nMatch host\n  User broken\nHost *\n  User plain\n",
            ),
            ("extra", "User included\nHost hidden\n"),
        ]);
        let (config, skipped) = parse(&home);

        assert_eq!(user(&config, "web").as_deref(), Some("plain"));
        assert_eq!(aliases(&config), Vec::<String>::new());
        let file = home.path().join(".ssh").join("config");
        let warning = |line, name| {
            format!(
                "{}:{line}: \"Match {name}\" is not supported, the block is ignored",
                file.display()
            )
        };
        assert_eq!(
            skipped,
            [warning(1, "exec"), warning(4, "!final"), warning(6, "host")]
        );
    }
}
