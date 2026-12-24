#![cfg(feature = "redis")]

use std::{
    env,
    io::{self, Write as _},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use ig_core::{
    AppError, ErrorCode, KeyContent, KeyError, KeyExpiry, KeyPatch, KeyRead, KeyRename, KeySearch,
    KeyWrite, KeyWriteMode, RedisDriver, RedisEncoding, RedisEntry, RedisKeyType, RedisText,
};
use ig_drivers::{Dialer, Login, RedisSession, Stream, open_redis};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

struct FarAway;

#[async_trait]
impl Dialer for FarAway {
    async fn dial(&self, host: &str, port: u16) -> Result<Stream, AppError> {
        let socket = TcpStream::connect((host, port)).await.unwrap();
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let (mut replies, mut requests) = socket.into_split();
        let (mut from_us, mut to_us) = tokio::io::split(theirs);
        tokio::spawn(async move { tokio::io::copy(&mut replies, &mut to_us).await });
        tokio::spawn(async move {
            let mut buffer = [0; 4096];
            while let Ok(length @ 1..) = from_us.read(&mut buffer).await {
                tokio::time::sleep(Duration::from_millis(20)).await;
                requests.write_all(&buffer[..length]).await.unwrap();
            }
        });
        Ok(Stream::new(ours))
    }
}

struct Db {
    driver: Arc<dyn RedisDriver>,
    index: u32,
}

impl Db {
    async fn open(index: u32) -> Option<Self> {
        let session = open("TEST_REDIS", "", "", None)?.await.unwrap();
        Some(Self {
            driver: session.driver,
            index,
        })
    }

    async fn run(&self, command: &str) -> String {
        self.try_run(command).await.unwrap()
    }

    async fn try_run(&self, command: &str) -> Result<String, KeyError> {
        let reply = self.driver.run_command(self.index, command).await?;
        Ok(reply.reply)
    }

    async fn search(
        &self,
        pattern: &str,
        kind: Option<RedisKeyType>,
        limit: u32,
    ) -> Vec<(String, RedisKeyType)> {
        let mut search = KeySearch {
            pattern: pattern.to_owned(),
            kind,
            cursor: None,
            limit,
        };
        let mut keys = Vec::new();
        loop {
            let page = self.driver.search_keys(self.index, &search).await.unwrap();
            keys.extend(page.keys.into_iter().map(|key| (key.key.text, key.kind)));
            search.cursor = page.cursor;
            if search.cursor.is_none() {
                keys.sort_by(|one, other| one.0.cmp(&other.0));
                keys.dedup();
                return keys;
            }
        }
    }

    async fn read(
        &self,
        key: &str,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<KeyContent, KeyError> {
        let read = KeyRead {
            key: utf8(key),
            cursor,
            limit,
            text_limit: 10,
        };
        self.driver.get_key(self.index, &read).await
    }

    async fn write(
        &self,
        key: &str,
        kind: RedisKeyType,
        entries: Vec<RedisEntry>,
        mode: KeyWriteMode,
        ttl_ms: Option<u64>,
    ) -> Result<(), KeyError> {
        let write = KeyWrite {
            key: utf8(key),
            kind,
            entries,
            ttl_ms,
            mode,
        };
        self.driver.set_key(self.index, &write).await
    }

    async fn patch(
        &self,
        key: &str,
        put: Vec<RedisEntry>,
        remove: Vec<RedisEntry>,
    ) -> Result<u64, KeyError> {
        let patch = KeyPatch {
            key: utf8(key),
            put,
            remove,
        };
        let affected = self.driver.patch_key(self.index, &patch).await?;
        Ok(affected.affected)
    }
}

fn open(
    server: &str,
    username: &str,
    password: &str,
    database: Option<&str>,
) -> Option<impl Future<Output = Result<RedisSession, AppError>> + use<>> {
    let Ok(server) = env::var(server) else {
        io::stderr()
            .write_all(b"SKIPPED: TEST_REDIS is not set, run tests/with-redis.sh\n")
            .unwrap();
        return None;
    };
    Some(open_redis(
        login(&server, username, password, database),
        None,
    ))
}

fn login(server: &str, username: &str, password: &str, database: Option<&str>) -> Login {
    Login {
        server: server.to_owned(),
        username: username.to_owned(),
        password: password.to_owned(),
        database: database.map(str::to_owned),
    }
}

async fn open_code(server: &str, username: &str, password: &str) -> ErrorCode {
    let opening = open(server, username, password, None).unwrap();
    opening.await.err().unwrap().code
}

fn utf8(text: &str) -> RedisText {
    RedisText {
        text: text.to_owned(),
        encoding: RedisEncoding::Utf8,
    }
}

fn base64(text: &str) -> RedisText {
    RedisText {
        text: text.to_owned(),
        encoding: RedisEncoding::Base64,
    }
}

fn value(text: &str) -> RedisEntry {
    RedisEntry {
        field: None,
        value: utf8(text),
        score: None,
        id: None,
        truncated: false,
    }
}

fn pair(field: &str, text: &str) -> RedisEntry {
    RedisEntry {
        field: Some(utf8(field)),
        ..value(text)
    }
}

fn scored(text: &str, score: &str) -> RedisEntry {
    RedisEntry {
        score: Some(score.to_owned()),
        ..value(text)
    }
}

fn message(id: Option<&str>, field: &str, text: &str) -> RedisEntry {
    RedisEntry {
        id: id.map(str::to_owned),
        ..pair(field, text)
    }
}

fn code(error: KeyError) -> ErrorCode {
    match error {
        KeyError::Other(error) => error.code,
        other => panic!("{other:?} has no code"),
    }
}

#[tokio::test]
async fn signs_in_with_every_method() {
    let Some(opening) = open("TEST_REDIS", "", "", Some("3")) else {
        return;
    };
    let session = opening.await.unwrap();
    assert_eq!(session.server, env::var("TEST_REDIS").unwrap());
    let password = env::var("TEST_REDIS_PASSWORD").unwrap();

    let opening = open("TEST_REDIS_LOCKED", "", &password, None).unwrap();
    opening.await.unwrap();
    let opening = open("TEST_REDIS_LOCKED", "default", &password, None).unwrap();
    opening.await.unwrap();
    for username in ["", "default", "limited"] {
        let missing = open_code("TEST_REDIS_LOCKED", username, "").await;
        assert_eq!(missing, ErrorCode::PasswordRequired, "{username}");
        let wrong = open_code("TEST_REDIS_LOCKED", username, "wrong").await;
        assert_eq!(wrong, ErrorCode::LoginFailed, "{username}");
    }
    assert_eq!(
        open_code("TEST_REDIS", "", "needless").await,
        ErrorCode::LoginFailed
    );

    for (database, expected) in [
        ("99", ErrorCode::DatabaseNotFound),
        ("abc", ErrorCode::RequestInvalid),
    ] {
        let opening = open("TEST_REDIS", "", "", Some(database)).unwrap();
        assert_eq!(opening.await.err().unwrap().code, expected);
    }
    let nowhere = open_redis(login("127.0.0.1:1", "", "", None), None).await;
    assert_eq!(nowhere.err().unwrap().code, ErrorCode::Unreachable);
}

#[tokio::test]
async fn works_with_a_limited_user() {
    let Ok(password) = env::var("TEST_REDIS_PASSWORD") else {
        return;
    };
    let opening = open("TEST_REDIS_LOCKED", "limited", &password, None).unwrap();
    let db = Db {
        driver: opening.await.unwrap().driver,
        index: 0,
    };
    let opening = open("TEST_REDIS_LOCKED", "", &password, None).unwrap();
    let admin = Db {
        driver: opening.await.unwrap().driver,
        index: 0,
    };
    admin.run("SET secret 1").await;

    let overview = db.driver.overview().await.unwrap();
    assert_eq!(overview.version, None);
    assert_eq!(overview.databases.len(), 16);
    assert_eq!(overview.databases[0].keys, None);
    db.write(
        "app:1",
        RedisKeyType::Hash,
        vec![pair("a", "b")],
        KeyWriteMode::Create,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        db.search("", None, 10).await,
        [
            ("app:1".to_owned(), RedisKeyType::Hash),
            ("secret".to_owned(), RedisKeyType::Other),
        ]
    );
    let refused = db
        .write(
            "secret",
            RedisKeyType::Set,
            vec![value("a")],
            KeyWriteMode::Replace,
            None,
        )
        .await;
    let Err(KeyError::Other(error)) = refused else {
        panic!("the write should be refused");
    };
    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert!(error.message.unwrap().starts_with("NOPERM"));
    assert_eq!(admin.run("GET secret").await, "\"1\"");
}

#[tokio::test]
async fn connects_over_tls_and_through_a_dialer() {
    struct Counting(AtomicUsize);

    #[async_trait]
    impl Dialer for Counting {
        async fn dial(&self, host: &str, port: u16) -> Result<Stream, AppError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            let socket = TcpStream::connect((host, port)).await;
            Ok(Stream::new(socket.map_err(|_| ErrorCode::SshUnreachable)?))
        }
    }

    let Ok(server) = env::var("TEST_REDIS_TLS") else {
        return;
    };
    let dialer = Arc::new(Counting(AtomicUsize::new(0)));
    let through = open_redis(login(&server, "", "", None), Some(dialer.clone())).await;
    let through = through.unwrap();
    assert_eq!(through.server, server);
    assert_eq!(dialer.0.load(Ordering::Relaxed), 1);
    assert!(through.driver.overview().await.unwrap().version.is_some());
    let direct = open_redis(login(&server, "", "", None), None).await;
    direct.unwrap().driver.overview().await.unwrap();

    let plain = server.strip_prefix("rediss://").unwrap();
    let mismatch = open_redis(login(plain, "", "", None), None).await;
    assert_eq!(mismatch.err().unwrap().code, ErrorCode::Unreachable);
}

#[tokio::test]
async fn describes_the_server() {
    let Some(db) = Db::open(4).await else { return };
    db.run("MSET a 1 b 2").await;

    let overview = db.driver.overview().await.unwrap();
    assert_eq!(overview.databases.len(), 16);
    assert_eq!(overview.databases[4].keys, Some(2));
    assert_eq!(overview.databases[15].keys, Some(0));
    assert!(overview.used_memory_bytes.unwrap() > 0);
    let major: u32 = overview
        .version
        .unwrap()
        .split('.')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((7..=8).contains(&major));
}

#[tokio::test]
async fn searches_by_pattern_and_type() {
    let Some(db) = Db::open(5).await else { return };
    db.run("MSET user:1 a user:2 b other c").await;
    db.run("HSET user:3 a 1").await;
    db.run("PEXPIRE user:1 60000").await;
    db.run(r#"SET "\xff\x00" binary"#).await;

    let users = db.search("user:*", None, 1).await;
    assert_eq!(
        users.iter().map(|key| key.0.as_str()).collect::<Vec<_>>(),
        ["user:1", "user:2", "user:3"]
    );
    let hashes = db.search("", Some(RedisKeyType::Hash), 100).await;
    assert_eq!(hashes, [("user:3".to_owned(), RedisKeyType::Hash)]);
    assert_eq!(db.search("", Some(RedisKeyType::Other), 100).await, []);
    assert_eq!(db.search("", None, 100).await.len(), 5);

    let search = KeySearch {
        pattern: "user:1".to_owned(),
        kind: None,
        cursor: None,
        limit: 1000,
    };
    let page = db.driver.search_keys(db.index, &search).await.unwrap();
    let key = &page.keys[0];
    assert!(
        key.ttl_ms
            .is_some_and(|ttl_ms| (1..=60_000).contains(&ttl_ms))
    );
    assert!(key.bytes.unwrap() > 0);

    let mut read = KeyRead {
        key: base64("/wA="),
        cursor: None,
        limit: 1,
        text_limit: 100,
    };
    let binary = db.driver.get_key(db.index, &read).await.unwrap();
    assert_eq!(binary.key.key, base64("/wA="));
    assert_eq!(binary.entries, [value("binary")]);
    read.key = base64("/wE=");
    let missing = db.driver.get_key(db.index, &read).await;
    assert_eq!(missing, Err(KeyError::NotFound));
}

#[tokio::test]
async fn searches_a_million_keys_in_short_calls() {
    let Some(db) = Db::open(6).await else { return };
    db.run("DEBUG POPULATE 1000000 filler 3").await;
    db.run("SET needle 1").await;

    let mut search = KeySearch {
        pattern: "needle".to_owned(),
        kind: None,
        cursor: None,
        limit: 100,
    };
    let (mut calls, mut slowest, mut found) = (0, Duration::ZERO, 0);
    loop {
        let started = Instant::now();
        let page = db.driver.search_keys(db.index, &search).await.unwrap();
        slowest = slowest.max(started.elapsed());
        calls += 1;
        found += page.keys.len();
        search.cursor = page.cursor;
        if search.cursor.is_none() {
            break;
        }
    }
    println!("{calls} calls, slowest {slowest:?}");
    assert_eq!(found, 1);
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");

    search.pattern = String::new();
    let page = db.driver.search_keys(db.index, &search).await.unwrap();
    assert!((100..400).contains(&page.keys.len()));
    assert!(page.cursor.is_some());

    let server = env::var("TEST_REDIS").unwrap();
    let far = open_redis(login(&server, "", "", None), Some(Arc::new(FarAway))).await;
    let far = far.unwrap().driver;
    far.overview().await.unwrap();
    search.pattern = "nothing".to_owned();
    far.search_keys(db.index, &search).await.unwrap();
    let started = Instant::now();
    let page = far.search_keys(db.index, &search).await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(page.keys, []);
    assert!(page.cursor.is_some());
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    db.run("FLUSHDB ASYNC").await;
}

#[tokio::test]
async fn reads_every_type() {
    let Some(db) = Db::open(7).await else { return };
    db.run("SET string 0123456789abc").await;
    db.run("HSET hash f v long 0123456789abc").await;
    db.run("RPUSH list a b c").await;
    db.run("SADD set a").await;
    db.run("ZADD zset 1.5 a -inf b +inf c").await;
    for sequence in 1..=3 {
        db.run(&format!("XADD stream 5-{sequence} a {sequence} b x"))
            .await;
    }

    let string = db.read("string", None, 10).await.unwrap();
    assert_eq!((string.length, string.cursor), (13, None));
    let clipped = RedisEntry {
        truncated: true,
        ..value("0123456789")
    };
    assert_eq!(string.entries, [clipped]);

    let hash = db.read("hash", None, 10).await.unwrap();
    assert_eq!(hash.length, 2);
    assert!(hash.entries.contains(&pair("f", "v")));
    let set = db.read("set", None, 10).await.unwrap();
    assert_eq!(set.entries, [value("a")]);

    let list = db.read("list", None, 2).await.unwrap();
    assert_eq!(list.entries, [pair("0", "a"), pair("1", "b")]);
    let list = db.read("list", list.cursor, 2).await.unwrap();
    assert_eq!((list.length, list.cursor), (3, None));
    assert_eq!(list.entries, [pair("2", "c")]);

    let zset = db.read("zset", None, 10).await.unwrap();
    assert_eq!(
        zset.entries,
        [scored("b", "-inf"), scored("a", "1.5"), scored("c", "inf")]
    );

    let stream = db.read("stream", None, 2).await.unwrap();
    assert_eq!(stream.entries.len(), 4);
    let stream = db.read("stream", stream.cursor, 2).await.unwrap();
    assert_eq!((stream.length, stream.cursor), (3, None));
    assert_eq!(
        stream.entries,
        [
            message(Some("5-3"), "a", "3"),
            message(Some("5-3"), "b", "x")
        ]
    );

    for _ in 0..12 {
        db.run("EVAL \"for i=1,1000 do redis.call('HSET', KEYS[1], redis.call('INCR', 'n'), i) end\" 1 big")
            .await;
    }
    let mut cursor = None;
    let mut fields = 0;
    loop {
        let page = db.read("big", cursor, 1000).await.unwrap();
        fields += page.entries.len();
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(fields, 12_000);
}

#[tokio::test]
async fn creates_and_replaces_every_type() {
    let Some(db) = Db::open(8).await else { return };
    let cases = [
        (RedisKeyType::String, vec![value("a b")]),
        (RedisKeyType::Hash, vec![pair("a", "1"), pair("b", "")]),
        (RedisKeyType::List, vec![pair("0", "b"), pair("1", "a")]),
        (RedisKeyType::Set, vec![value("a")]),
        (
            RedisKeyType::Zset,
            vec![scored("a", "1"), scored("b", "2.5")],
        ),
        (
            RedisKeyType::Stream,
            vec![
                message(Some("1-1"), "a", "1"),
                message(Some("1-1"), "b", "2"),
                message(Some("1-2"), "a", "3"),
            ],
        ),
    ];
    for (kind, entries) in &cases {
        let write = |mode, ttl_ms| db.write("key", *kind, entries.clone(), mode, ttl_ms);
        write(KeyWriteMode::Replace, Some(60_000)).await.unwrap();
        let read = db.read("key", None, 10).await.unwrap();
        assert_eq!(read.key.kind, *kind);
        assert!(read.key.ttl_ms.is_some_and(|ttl_ms| ttl_ms <= 60_000));
        assert_eq!(&read.entries, entries);

        assert_eq!(
            write(KeyWriteMode::Create, None).await,
            Err(KeyError::Exists)
        );
        write(KeyWriteMode::Replace, None).await.unwrap();
        assert_eq!(db.read("key", None, 10).await.unwrap().key.ttl_ms, None);
    }
    db.write(
        "other",
        RedisKeyType::Set,
        vec![value("a")],
        KeyWriteMode::Create,
        None,
    )
    .await
    .unwrap();
    assert_eq!(db.run("DBSIZE").await, "(integer) 2");
}

#[tokio::test]
async fn a_failed_replace_keeps_the_old_key() {
    let Some(db) = Db::open(9).await else { return };
    db.run("SET key old").await;

    let backwards = vec![
        message(Some("2-1"), "a", "1"),
        message(Some("1-1"), "a", "2"),
    ];
    let broken = [
        (RedisKeyType::Stream, backwards, ErrorCode::QueryFailed),
        (
            RedisKeyType::Zset,
            vec![scored("a", "many")],
            ErrorCode::RequestInvalid,
        ),
        (RedisKeyType::Hash, vec![], ErrorCode::RequestInvalid),
        (
            RedisKeyType::Hash,
            vec![value("no field")],
            ErrorCode::RequestInvalid,
        ),
        (
            RedisKeyType::String,
            vec![value("a"), value("b")],
            ErrorCode::RequestInvalid,
        ),
    ];
    for (kind, entries, expected) in broken {
        let error = db
            .write("key", kind, entries, KeyWriteMode::Replace, None)
            .await
            .unwrap_err();
        assert_eq!(code(error), expected);
    }
    let zero = db
        .write(
            "key",
            RedisKeyType::Set,
            vec![value("a")],
            KeyWriteMode::Replace,
            Some(0),
        )
        .await;
    assert_eq!(code(zero.unwrap_err()), ErrorCode::RequestInvalid);
    assert_eq!(db.run("GET key").await, "\"old\"");
    assert_eq!(db.run("DBSIZE").await, "(integer) 1");
}

#[tokio::test]
async fn readers_never_see_a_half_replaced_key() {
    let Some(db) = Db::open(10).await else {
        return;
    };
    let entries = |text: &str| -> Vec<_> {
        (0..3000)
            .map(|index| pair(&index.to_string(), text))
            .collect()
    };
    let replace = |text: &str| {
        db.write(
            "key",
            RedisKeyType::Hash,
            entries(text),
            KeyWriteMode::Replace,
            None,
        )
    };
    replace("first").await.unwrap();
    let writing = async {
        for round in 0..20 {
            replace(&round.to_string()).await.unwrap();
        }
    };
    let reading = async {
        loop {
            let length = db.run("HLEN key").await;
            assert_eq!(length, "(integer) 3000");
        }
    };
    tokio::select! {
        () = writing => {}
        () = reading => {}
    }
}

#[tokio::test]
async fn edits_entries_and_keeps_the_expiry() {
    let Some(db) = Db::open(11).await else {
        return;
    };
    db.run("SET string old PX 60000").await;
    db.run("HSET hash a 1 b 2").await;
    db.run("PEXPIRE hash 60000").await;
    db.run("RPUSH list a b a c").await;
    db.run("SADD set a b").await;
    db.run("ZADD zset 1 a 2 b").await;
    db.run("XADD stream 1-1 a 1").await;

    assert_eq!(db.patch("string", vec![value("new")], vec![]).await, Ok(1));
    let string = db.read("string", None, 10).await.unwrap();
    assert_eq!(string.entries, [value("new")]);
    assert!(string.key.ttl_ms.is_some());

    let renamed = db
        .patch(
            "hash",
            vec![pair("c", "3")],
            vec![pair("a", "1"), pair("b", "2")],
        )
        .await;
    assert_eq!(renamed, Ok(3));
    let hash = db.read("hash", None, 10).await.unwrap();
    assert_eq!(hash.entries, [pair("c", "3")]);
    assert!(hash.key.ttl_ms.is_some());

    let edited = db
        .patch(
            "list",
            vec![pair("3", "C"), value("d")],
            vec![pair("2", "a")],
        )
        .await;
    assert_eq!(edited, Ok(3));
    assert_eq!(
        db.run("LRANGE list 0 -1").await,
        "1) \"a\"\n2) \"b\"\n3) \"C\"\n4) \"d\""
    );
    for stale in [pair("0", "z"), pair("9", "a")] {
        let error = db.patch("list", vec![], vec![stale]).await.unwrap_err();
        assert_eq!(code(error), ErrorCode::RowChanged);
    }

    let swapped = db.patch("set", vec![value("c")], vec![value("a")]).await;
    assert_eq!(swapped, Ok(2));
    let scores = db
        .patch(
            "zset",
            vec![scored("a", "9")],
            vec![scored("a", "1"), scored("b", "2")],
        )
        .await;
    assert_eq!(scores, Ok(2));
    let zset = db.read("zset", None, 10).await.unwrap();
    assert_eq!(zset.entries, [scored("a", "9")]);
    let streamed = db
        .patch(
            "stream",
            vec![message(None, "b", "2")],
            vec![message(Some("1-1"), "a", "1")],
        )
        .await;
    assert_eq!(streamed, Ok(2));

    let missing = db.patch("missing", vec![value("a")], vec![]).await;
    assert_eq!(missing, Err(KeyError::NotFound));
    let mut clipped = value("a");
    clipped.truncated = true;
    let error = db.patch("set", vec![], vec![clipped]).await.unwrap_err();
    assert_eq!(code(error), ErrorCode::RequestInvalid);
}

#[tokio::test]
async fn renames_expires_and_deletes() {
    let Some(db) = Db::open(12).await else {
        return;
    };
    db.run("MSET a 1 b 2").await;
    let rename = |key: &str, to: &str, overwrite| {
        let rename = KeyRename {
            key: utf8(key),
            to: utf8(to),
            overwrite,
        };
        let driver = db.driver.clone();
        async move { driver.rename_key(12, &rename).await }
    };
    assert_eq!(rename("a", "b", false).await, Err(KeyError::Exists));
    assert_eq!(rename("a", "c", false).await, Ok(()));
    assert_eq!(rename("c", "b", true).await, Ok(()));
    assert_eq!(rename("c", "d", true).await, Err(KeyError::NotFound));
    assert_eq!(rename("c", "d", false).await, Err(KeyError::NotFound));

    let expire = |key: &str, ttl_ms| {
        let expiry = KeyExpiry {
            key: utf8(key),
            ttl_ms,
        };
        let driver = db.driver.clone();
        async move { driver.expire_key(12, &expiry).await }
    };
    expire("b", Some(60_000)).await.unwrap();
    assert!(db.read("b", None, 1).await.unwrap().key.ttl_ms.is_some());
    expire("b", None).await.unwrap();
    expire("b", None).await.unwrap();
    assert_eq!(db.read("b", None, 1).await.unwrap().key.ttl_ms, None);
    assert_eq!(expire("c", Some(1)).await, Err(KeyError::NotFound));
    assert_eq!(expire("c", None).await, Err(KeyError::NotFound));

    let keys = [utf8("b"), utf8("missing")];
    let deleted = db.driver.delete_keys(12, &keys).await.unwrap();
    assert_eq!(deleted.affected, 1);
    assert_eq!(db.driver.delete_keys(12, &[]).await.unwrap().affected, 0);
}

#[tokio::test]
async fn runs_commands_in_the_chosen_database() {
    let Some(db) = Db::open(13).await else {
        return;
    };
    assert_eq!(db.run(r#"SET "a b" 'x y'"#).await, "OK");
    assert_eq!(db.run("GET \"a b\"").await, "\"x y\"");
    assert_eq!(db.run("GET nothing").await, "(nil)");
    assert!(db.run("INFO server").await.contains("\r\nredis_version:"));
    let Err(KeyError::Other(error)) = db.try_run("INCR \"a b\"").await else {
        panic!("INCR should fail");
    };
    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert_eq!(
        error.message.as_deref(),
        Some("ERR value is not an integer or out of range")
    );
    assert_eq!(
        db.try_run("LPUSH \"a b\" 1").await,
        Err(KeyError::WrongType)
    );
}

#[tokio::test]
async fn reconnects_after_the_server_drops_the_connection() {
    let Some(db) = Db::open(14).await else {
        return;
    };
    db.run("SET a 1").await;
    db.read("a", None, 1).await.unwrap();
    let clients = db.run("CLIENT LIST").await;
    let ours = clients
        .lines()
        .find(|line| line.contains(" db=14 ") && !line.contains("cmd=client"))
        .unwrap();
    let id = ours.split(['=', ' ']).nth(1).unwrap();
    assert_eq!(db.run(&format!("CLIENT KILL ID {id}")).await, "(integer) 1");
    tokio::time::sleep(Duration::from_millis(50)).await;

    db.read("a", None, 1).await.unwrap();
}
