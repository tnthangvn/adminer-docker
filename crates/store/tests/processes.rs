use std::{
    collections::HashSet,
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

use ig_core::System;
use ig_store::{Connection, ProfileInput, Store, config_dir};

const CHILD: &str = "ADMINER_INSTRUMENT_TEST_CHILD";
const START: &str = "ADMINER_INSTRUMENT_TEST_START";

fn input(name: &str) -> ProfileInput {
    ProfileInput {
        name: name.to_owned(),
        save_passwords: true,
        connection: Connection {
            system: System::Postgresql,
            server: "localhost".to_owned(),
            username: "tester".to_owned(),
            password: None,
            database: None,
            ssh: None,
        },
    }
}

fn child(test: &str) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, "1")
        .stdout(Stdio::piped());
    command
}

fn writer(home: &Path, start: &Path) -> Child {
    child("writes_profiles")
        .env("ADMINER_INSTRUMENT_HOME", home)
        .env(START, start)
        .spawn()
        .unwrap()
}

fn created(output: impl BufRead) -> Vec<String> {
    output
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| line.strip_prefix("created ").map(str::to_owned))
        .collect()
}

#[test]
fn writes_profiles() {
    if env::var_os(CHILD).is_none() {
        return;
    }
    let start = PathBuf::from(env::var_os(START).unwrap());
    let store = Store::new(config_dir().unwrap());
    while !start.exists() {
        thread::yield_now();
    }

    let mut output = std::io::stdout();
    for index in 0..25 {
        let profile = store.create(input(&index.to_string())).unwrap();
        writeln!(output, "\ncreated {}", profile.id).unwrap();
    }
}

#[test]
fn prints_the_config_dir() {
    if env::var_os(CHILD).is_some() {
        println!("\ncreated {}", config_dir().unwrap().display());
    }
}

#[test]
fn processes_starting_together_share_one_key_and_lose_nothing() {
    for _ in 0..5 {
        let root = tempfile::tempdir().unwrap();
        let (home, start) = (root.path().join("config"), root.path().join("start"));
        let children: Vec<_> = (0..6).map(|_| writer(&home, &start)).collect();
        thread::sleep(Duration::from_millis(100));
        fs::write(&start, "").unwrap();

        let mut expected = HashSet::new();
        for child in children {
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            expected.extend(created(output.stdout.as_slice()));
        }

        let saved: HashSet<_> = Store::new(&home)
            .list()
            .unwrap()
            .into_iter()
            .map(|profile| profile.id)
            .collect();
        assert_eq!(expected.len(), 6 * 25);
        assert_eq!(saved, expected);
    }
}

#[test]
fn killing_a_writer_keeps_every_confirmed_profile() {
    let root = tempfile::tempdir().unwrap();
    let (home, start) = (root.path().join("config"), root.path().join("start"));
    fs::write(&start, "").unwrap();
    let store = Store::new(&home);
    let mut confirmed = HashSet::new();
    let mut interrupted = 0;

    for round in 0..30 {
        let mut child = writer(&home, &start);
        let output = BufReader::new(child.stdout.take().unwrap());
        let reader = thread::spawn(move || created(output));
        thread::sleep(Duration::from_millis(3 + round * 2));
        child.kill().unwrap();
        interrupted += u32::from(!child.wait().unwrap().success());
        confirmed.extend(reader.join().unwrap());

        let saved: HashSet<_> = store.list().unwrap().into_iter().map(|p| p.id).collect();
        assert!(saved.is_superset(&confirmed), "round {round}");
    }
    assert!(interrupted > 0);
    assert!(!confirmed.is_empty());
}

#[test]
fn threads_writing_together_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());

    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for index in 0..10 {
                    store.create(input(&index.to_string())).unwrap();
                }
            });
        }
    });

    assert_eq!(store.list().unwrap().len(), 80);
}

#[test]
fn config_dir_prefers_the_override() {
    let root = tempfile::tempdir().unwrap();

    let output = child("prints_the_config_dir")
        .env("ADMINER_INSTRUMENT_HOME", root.path())
        .output()
        .unwrap();

    assert_eq!(
        created(output.stdout.as_slice()),
        [root.path().display().to_string()]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn config_dir_follows_xdg_then_home() {
    let root = tempfile::tempdir().unwrap();
    let ask = |xdg: Option<PathBuf>| {
        let mut command = child("prints_the_config_dir");
        command
            .env_remove("ADMINER_INSTRUMENT_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env("HOME", root.path());
        if let Some(xdg) = xdg {
            command.env("XDG_CONFIG_HOME", xdg);
        }
        created(command.output().unwrap().stdout.as_slice())
    };
    let expected = |dir: &str| [root.path().join(dir).display().to_string()];

    assert_eq!(
        ask(Some(root.path().join("xdg"))),
        expected("xdg/adminer-instrument")
    );
    assert_eq!(ask(None), expected(".config/adminer-instrument"));
}
