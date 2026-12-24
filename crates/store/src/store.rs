use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

use crate::{
    Profile, ProfileInput, StoreError,
    cipher::{self, KEY_LEN},
    folder,
};

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

struct Opened {
    path: PathBuf,
    key: [u8; KEY_LEN],
    profiles: Vec<Profile>,
    _lock: File,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn list(&self) -> Result<Vec<Profile>, StoreError> {
        let mut profiles = self.open()?.profiles;
        profiles.sort_by_cached_key(|profile| (profile.name.to_lowercase(), profile.id.clone()));
        Ok(profiles)
    }

    pub fn get(&self, id: &str) -> Result<Profile, StoreError> {
        let mut opened = self.open()?;
        let index = opened.position(id)?;
        Ok(opened.profiles.swap_remove(index))
    }

    pub fn create(&self, input: ProfileInput) -> Result<Profile, StoreError> {
        let mut opened = self.open()?;
        let id = URL_SAFE_NO_PAD.encode(cipher::random::<16>()?);
        let profile = Profile::build(id, input, None);
        opened.profiles.push(profile.clone());
        opened.save()?;
        Ok(profile)
    }

    pub fn update(&self, id: &str, input: ProfileInput) -> Result<Profile, StoreError> {
        let mut opened = self.open()?;
        let index = opened.position(id)?;
        let profile = Profile::build(id.to_owned(), input, Some(&opened.profiles[index]));
        opened.profiles[index] = profile.clone();
        opened.save()?;
        Ok(profile)
    }

    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        let mut opened = self.open()?;
        let index = opened.position(id)?;
        opened.profiles.remove(index);
        opened.save()
    }

    pub fn reset(&self) -> Result<(), StoreError> {
        let lock = self.lock()?;
        let (key, profiles) = (self.key_path(), self.profiles_path());
        match self.load() {
            Err(StoreError::Unreadable) => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(StoreError::Readable),
        }
        if folder::read(&key)?.is_some_and(|key| key.len() != KEY_LEN) {
            folder::set_aside(&key)?;
        }
        if fs::exists(&profiles)? {
            folder::set_aside(&profiles)?;
        }
        self.load()?;
        drop(lock);
        Ok(())
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join("master.key")
    }

    fn profiles_path(&self) -> PathBuf {
        self.dir.join("profiles.enc")
    }

    fn lock(&self) -> Result<File, StoreError> {
        folder::prepare(&self.dir)?;
        Ok(folder::lock(&self.dir.join("store.lock"))?)
    }

    fn open(&self) -> Result<Opened, StoreError> {
        let lock = self.lock()?;
        let (key, profiles) = self.load()?;
        Ok(Opened {
            path: self.profiles_path(),
            key,
            profiles,
            _lock: lock,
        })
    }

    fn load(&self) -> Result<([u8; KEY_LEN], Vec<Profile>), StoreError> {
        let path = self.profiles_path();
        let key = load_key(&self.key_path(), &path)?;
        let profiles = match folder::read(&path)? {
            Some(sealed) => serde_json::from_slice(&cipher::decrypt(&key, &sealed)?)
                .map_err(|_| StoreError::Unreadable)?,
            None => Vec::new(),
        };

        Ok((key, profiles))
    }
}

impl Opened {
    fn position(&self, id: &str) -> Result<usize, StoreError> {
        self.profiles
            .iter()
            .position(|profile| profile.id == id)
            .ok_or(StoreError::NotFound)
    }

    fn save(&self) -> Result<(), StoreError> {
        let data = serde_json::to_vec(&self.profiles).map_err(std::io::Error::from)?;
        folder::replace(&self.path, cipher::encrypt(&self.key, data)?.as_bytes())?;
        Ok(())
    }
}

fn load_key(path: &Path, profiles: &Path) -> Result<[u8; KEY_LEN], StoreError> {
    if !fs::exists(path)? {
        if fs::exists(profiles)? {
            return Err(StoreError::Unreadable);
        }
        folder::create(path, &cipher::random::<KEY_LEN>()?)?;
    }
    folder::restrict(path, 0o600)?;
    folder::read(path)?
        .and_then(|key| key.try_into().ok())
        .ok_or(StoreError::Unreadable)
}
