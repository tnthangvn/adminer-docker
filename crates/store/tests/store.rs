use std::{fs, path::Path};

use ig_core::System;
use ig_store::{Connection, ProfileInput, Secret, Ssh, SshSignIn, Store, StoreError};
use tempfile::TempDir;

fn input(name: &str) -> ProfileInput {
    ProfileInput {
        name: name.to_owned(),
        save_passwords: true,
        connection: Connection {
            system: System::Postgresql,
            server: "db.internal:5432".to_owned(),
            username: "reporter".to_owned(),
            password: Some(Secret::new("database-pass")),
            database: Some("sales".to_owned()),
            ssh: Some(Ssh {
                host: "bastion".to_owned(),
                user: Some("deploy".to_owned()),
                port: Some(2222),
                sign_in: SshSignIn::Key {
                    path: "id_ed25519".to_owned(),
                    passphrase: Some(Secret::new("key-pass")),
                },
            }),
        },
    }
}

fn without_secrets(name: &str) -> ProfileInput {
    let mut input = input(name);
    input.connection.password = None;
    set_sign_in(
        &mut input,
        SshSignIn::Key {
            path: "id_ed25519".to_owned(),
            passphrase: None,
        },
    );
    input
}

fn set_sign_in(input: &mut ProfileInput, sign_in: SshSignIn) {
    input.connection.ssh.as_mut().unwrap().sign_in = sign_in;
}

fn seeded() -> (TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let id = store.create(input("Sales")).unwrap().id;
    (dir, store, id)
}

fn profiles_file(dir: &Path) -> std::path::PathBuf {
    dir.join("profiles.enc")
}

fn assert_refused_and_untouched(dir: &Path, store: &Store, id: &str) {
    let before = fs::read(profiles_file(dir)).unwrap();
    let key = fs::read(dir.join("master.key")).ok();

    assert!(matches!(store.list(), Err(StoreError::Unreadable)));
    assert!(matches!(store.get(id), Err(StoreError::Unreadable)));
    assert!(matches!(
        store.create(input("New")),
        Err(StoreError::Unreadable)
    ));
    assert!(matches!(
        store.update(id, input("New")),
        Err(StoreError::Unreadable)
    ));
    assert!(matches!(store.delete(id), Err(StoreError::Unreadable)));

    assert_eq!(fs::read(profiles_file(dir)).unwrap(), before);
    assert_eq!(fs::read(dir.join("master.key")).ok(), key);
}

#[test]
fn starts_empty_and_creates_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("nested/config"));

    assert!(store.list().unwrap().is_empty());
    let key = fs::read(dir.path().join("nested/config/master.key")).unwrap();
    assert_eq!(key.len(), 32);
}

#[test]
fn reads_back_what_was_saved_after_reopening() {
    let (dir, _, id) = seeded();

    let profile = Store::new(dir.path()).get(&id).unwrap();

    assert_eq!(profile.name, "Sales");
    assert_eq!(profile.connection, input("Sales").connection);
    assert_eq!(profile.ssh_secret().unwrap().expose(), "key-pass");
}

#[test]
fn encrypts_every_field() {
    let (dir, _, id) = seeded();

    let sealed = fs::read_to_string(profiles_file(dir.path())).unwrap();

    assert!(sealed.starts_with("enc:v1:"));
    assert_eq!(sealed.split(':').count(), 5);
    for text in [id.as_str(), "Sales", "db.internal", "reporter", "bastion"] {
        assert!(!sealed.contains(text));
    }
}

#[test]
fn encrypts_the_same_data_differently_each_time() {
    let (dir, store, id) = seeded();
    let first = fs::read(profiles_file(dir.path())).unwrap();

    store.update(&id, input("Sales")).unwrap();

    assert_ne!(fs::read(profiles_file(dir.path())).unwrap(), first);
}

#[test]
fn lists_by_name_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    for name in ["beta", "Gamma", "Alpha"] {
        store.create(input(name)).unwrap();
    }

    let names: Vec<_> = store.list().unwrap().into_iter().map(|p| p.name).collect();

    assert_eq!(names, ["Alpha", "beta", "Gamma"]);
}

#[test]
fn deletes_only_the_given_profile() {
    let (_dir, store, id) = seeded();
    let other = store.create(input("Other")).unwrap();

    store.delete(&id).unwrap();

    assert_eq!(store.list().unwrap(), [other]);
    assert!(matches!(store.get(&id), Err(StoreError::NotFound)));
    assert!(matches!(store.delete(&id), Err(StoreError::NotFound)));
    assert!(matches!(
        store.update(&id, input("Gone")),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn keeps_saved_passwords_when_an_update_leaves_them_out() {
    let (_dir, store, id) = seeded();

    let profile = store.update(&id, without_secrets("Renamed")).unwrap();

    assert_eq!(profile.name, "Renamed");
    assert_eq!(profile.connection, input("Sales").connection);
    assert_eq!(store.get(&id).unwrap(), profile);
}

#[test]
fn empty_password_clears_the_saved_one() {
    let (_dir, store, id) = seeded();
    let mut change = without_secrets("Sales");
    change.connection.password = Some(Secret::new(""));

    let profile = store.update(&id, change).unwrap();

    assert_eq!(profile.connection.password, None);
    assert_eq!(profile.ssh_secret().unwrap().expose(), "key-pass");
}

#[test]
fn turning_off_saving_drops_every_password() {
    let (_dir, store, id) = seeded();
    let mut change = input("Sales");
    change.save_passwords = false;

    store.update(&id, change.clone()).unwrap();
    let created = store.create(change).unwrap();

    for id in [id, created.id] {
        let profile = store.get(&id).unwrap();
        assert_eq!(profile.connection.password, None);
        assert_eq!(profile.ssh_secret(), None);
    }
}

#[test]
fn changing_the_ssh_method_does_not_reuse_the_old_secret() {
    let (_dir, store, id) = seeded();
    let mut change = without_secrets("Sales");
    set_sign_in(&mut change, SshSignIn::Password { password: None });

    let profile = store.update(&id, change).unwrap();

    assert_eq!(profile.ssh_secret(), None);
}

#[test]
fn debug_output_hides_secrets() {
    let (_dir, store, id) = seeded();

    let text = format!("{:?} {:?}", store.get(&id).unwrap(), input("Sales"));

    assert!(!text.contains("database-pass"));
    assert!(!text.contains("key-pass"));
}

#[test]
fn refuses_a_wrong_key() {
    let (dir, store, id) = seeded();
    fs::write(dir.path().join("master.key"), [7; 32]).unwrap();

    assert_refused_and_untouched(dir.path(), &store, &id);
}

#[test]
fn refuses_a_damaged_key() {
    let (dir, store, id) = seeded();
    fs::write(dir.path().join("master.key"), [7; 5]).unwrap();

    assert_refused_and_untouched(dir.path(), &store, &id);
}

#[test]
fn refuses_a_missing_key_and_recovers_when_it_returns() {
    let (dir, store, id) = seeded();
    let key = fs::read(dir.path().join("master.key")).unwrap();
    fs::remove_file(dir.path().join("master.key")).unwrap();

    assert_refused_and_untouched(dir.path(), &store, &id);

    fs::write(dir.path().join("master.key"), key).unwrap();
    assert_eq!(store.get(&id).unwrap().name, "Sales");
}

#[test]
fn refuses_a_file_with_any_byte_changed() {
    let (dir, store, id) = seeded();
    let path = profiles_file(dir.path());
    let sealed = fs::read(&path).unwrap();

    for index in 0..sealed.len() {
        for mask in [1, 0x20, 0x80] {
            let mut damaged = sealed.clone();
            damaged[index] ^= mask;
            fs::write(&path, &damaged).unwrap();
            assert!(
                matches!(store.list(), Err(StoreError::Unreadable)),
                "byte {index} mask {mask}"
            );
        }
    }
    assert_refused_and_untouched(dir.path(), &store, &id);

    fs::write(&path, &sealed).unwrap();
    assert_eq!(store.get(&id).unwrap().name, "Sales");
}

#[test]
fn refuses_a_file_cut_short_or_extended() {
    let (dir, store, id) = seeded();
    let path = profiles_file(dir.path());
    let sealed = fs::read(&path).unwrap();

    for length in 0..sealed.len() {
        fs::write(&path, &sealed[..length]).unwrap();
        assert!(matches!(store.list(), Err(StoreError::Unreadable)));
    }
    fs::write(&path, [sealed.as_slice(), b"\n"].concat()).unwrap();

    assert_refused_and_untouched(dir.path(), &store, &id);
}

fn set_aside(dir: &Path, name: &str) -> Vec<Vec<u8>> {
    let prefix = format!("{name}.unreadable-");
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_str().unwrap().starts_with(&prefix))
        .map(|entry| fs::read(entry.path()).unwrap())
        .collect()
}

#[test]
fn reset_refuses_while_the_profiles_can_be_read() {
    let (dir, store, id) = seeded();

    assert!(matches!(store.reset(), Err(StoreError::Readable)));

    assert_eq!(store.get(&id).unwrap().name, "Sales");
    assert!(set_aside(dir.path(), "profiles.enc").is_empty());
}

#[test]
fn reset_keeps_the_unreadable_files_and_starts_again() {
    let keys: [(Option<&[u8]>, usize); 3] = [(None, 0), (Some(&[7; 32]), 0), (Some(&[7; 5]), 1)];
    for (key, keys_set_aside) in keys {
        let (dir, store, _) = seeded();
        let sealed = fs::read(profiles_file(dir.path())).unwrap();
        fs::remove_file(dir.path().join("master.key")).unwrap();
        if let Some(key) = key {
            fs::write(dir.path().join("master.key"), key).unwrap();
        }

        store.reset().unwrap();

        assert!(store.list().unwrap().is_empty());
        store.create(input("New")).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(set_aside(dir.path(), "profiles.enc"), [sealed]);
        assert_eq!(set_aside(dir.path(), "master.key").len(), keys_set_aside);
    }
}

#[test]
fn repeated_resets_keep_every_file() {
    let (dir, store, _) = seeded();
    for _ in 0..3 {
        fs::write(profiles_file(dir.path()), "damaged").unwrap();
        store.reset().unwrap();
        store.create(input("New")).unwrap();
    }

    assert_eq!(set_aside(dir.path(), "profiles.enc").len(), 3);
}

#[test]
fn ignores_drafts_left_by_an_interrupted_write() {
    let (dir, store, id) = seeded();
    fs::write(dir.path().join("profiles.enc.tmp"), "enc:v1:half").unwrap();
    fs::write(dir.path().join("master.key.tmp"), "half").unwrap();

    assert_eq!(store.get(&id).unwrap().name, "Sales");
    store.create(input("Next")).unwrap();

    assert_eq!(store.list().unwrap().len(), 2);
    assert!(!dir.path().join("profiles.enc.tmp").exists());
}

#[test]
fn saving_never_writes_into_the_previous_file() {
    let (dir, store, _) = seeded();
    let path = profiles_file(dir.path());
    let previous = dir.path().join("previous");
    fs::hard_link(&path, &previous).unwrap();
    let before = fs::read(&previous).unwrap();

    store.create(input("Next")).unwrap();

    assert_eq!(fs::read(&previous).unwrap(), before);
    assert_ne!(fs::read(&path).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_open_the_files() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("config");
    let store = Store::new(&dir);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let files = ["master.key", "profiles.enc", "store.lock"];
    store.create(input("Sales")).unwrap();

    assert_eq!(mode(&dir), 0o700);
    for file in files {
        assert_eq!(mode(&dir.join(file)), 0o600, "{file}");
    }

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    for file in files {
        fs::set_permissions(dir.join(file), fs::Permissions::from_mode(0o644)).unwrap();
    }
    store.create(input("Next")).unwrap();

    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("master.key")), 0o600);
    assert_eq!(mode(&dir.join("profiles.enc")), 0o600);
}
