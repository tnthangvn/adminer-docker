use std::{
    env,
    process::{Output, Stdio},
};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{AppError, ByteSink, ByteSource};
use tokio::{io::AsyncWriteExt, process::Command};
use tokio_postgres::Client;

pub struct Chunks(pub Vec<Bytes>);

impl Chunks {
    pub fn new(content: &[u8], size: usize) -> Self {
        Self(
            content
                .chunks(size)
                .rev()
                .map(Bytes::copy_from_slice)
                .collect(),
        )
    }
}

#[async_trait]
impl ByteSource for Chunks {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        Ok(self.0.pop())
    }
}

#[derive(Default)]
pub struct Files(pub Vec<(String, Vec<u8>)>);

#[async_trait]
impl ByteSink for Files {
    async fn start_file(&mut self, table: &str) -> Result<(), AppError> {
        self.0.push((table.to_owned(), Vec::new()));
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        if self.0.is_empty() {
            self.0.push((String::new(), Vec::new()));
        }
        self.0.last_mut().unwrap().1.extend_from_slice(&bytes);
        Ok(())
    }
}

pub async fn in_container(program: &[&str], input: &str) -> String {
    let output = run_in_container(program, input.as_bytes()).await;
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program:?}: {errors}");
    String::from_utf8(output.stdout).unwrap()
}

pub async fn run_in_container(program: &[&str], input: &[u8]) -> Output {
    let container = env::var("TEST_POSTGRES_CONTAINER").unwrap();
    let mut child = Command::new("docker")
        .args(["exec", "--interactive", "--user", "postgres", &container])
        .args(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_owned();
    let writing = tokio::spawn(async move { stdin.write_all(&input).await });
    let output = child.wait_with_output().await.unwrap();
    let _ = writing.await.unwrap();
    output
}

pub async fn declare_inherited_columns(client: &Client) {
    let script = "UPDATE pg_attribute SET attislocal = true
        WHERE attislocal = false AND attrelid IN (SELECT inhrelid FROM pg_inherits);
        UPDATE pg_constraint SET conislocal = true
        WHERE conislocal = false AND conrelid IN (SELECT inhrelid FROM pg_inherits)";
    client.batch_execute(script).await.unwrap();
}

pub async fn dump(database: &str) -> String {
    dump_with(&[], database).await
}

pub async fn dump_with(options: &[&str], database: &str) -> String {
    let command = [&["pg_dump"], options, &["--dbname", database]].concat();
    let dump = in_container(&command, "").await;
    let lines = dump.lines().filter(|line| !line.contains("restrict "));
    let lines = lines.map(|line| match line.split_once(" CONSTRAINT ") {
        Some((column, rest)) if rest.contains("_not_null NOT NULL") => {
            let end = rest.rfind("NOT NULL").unwrap();
            format!("{column} {}", &rest[end..])
        }
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[track_caller]
pub fn assert_same_dump(actual: &str, expected: &str) {
    let mut missing: Vec<_> = expected.lines().collect();
    let mut extra = Vec::new();
    for line in actual.lines() {
        match missing.iter().position(|other| *other == line) {
            Some(index) => drop(missing.remove(index)),
            None => extra.push(line),
        }
    }
    let show = |lines: &[&str]| {
        lines
            .iter()
            .take(60)
            .copied()
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing:\n{}\n\nextra:\n{}",
        show(&missing),
        show(&extra)
    );
}
