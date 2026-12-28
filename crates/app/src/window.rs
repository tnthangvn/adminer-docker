use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use ig_server::folder;

use crate::detached;

const FOLDER: &str = "window";
const LINUX_NAMES: [&str; 10] = [
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
    "brave-browser",
    "brave",
    "vivaldi",
    "vivaldi-stable",
];
const MAC_BUNDLES: [&str; 5] = [
    "Google Chrome",
    "Chromium",
    "Microsoft Edge",
    "Brave Browser",
    "Vivaldi",
];
const WINDOWS_PROGRAMS: [&str; 5] = [
    "Google/Chrome/Application/chrome.exe",
    "Chromium/Application/chrome.exe",
    "BraveSoftware/Brave-Browser/Application/brave.exe",
    "Vivaldi/Application/vivaldi.exe",
    "Microsoft/Edge/Application/msedge.exe",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

pub fn open(config_dir: &Path, link: &str) -> bool {
    open_on(
        Platform::current(),
        |name| env::var_os(name),
        config_dir,
        link,
    )
}

pub fn is_in_front_of_the_user() -> bool {
    is_local_screen(Platform::current(), |name| env::var_os(name))
}

fn is_local_screen(platform: Platform, variable: impl Fn(&str) -> Option<OsString>) -> bool {
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    set("SSH_CONNECTION").is_none() && has_display(platform, set)
}

fn has_display(platform: Platform, set: impl Fn(&str) -> Option<OsString>) -> bool {
    platform != Platform::Linux || set("DISPLAY").is_some() || set("WAYLAND_DISPLAY").is_some()
}

fn open_on(
    platform: Platform,
    variable: impl Fn(&str) -> Option<OsString>,
    config_dir: &Path,
    link: &str,
) -> bool {
    let Some(browser) = find(platform, variable, is_usable) else {
        return false;
    };
    let Some(profile) = prepare_profile(config_dir) else {
        return false;
    };
    detached::start(&browser, &arguments(platform, &profile, link)).is_ok()
}

fn find(
    platform: Platform,
    variable: impl Fn(&str) -> Option<OsString>,
    usable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    candidates(platform, variable)
        .into_iter()
        .find(|path| usable(path))
}

fn candidates(platform: Platform, variable: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    match platform {
        Platform::Linux => {
            if !has_display(platform, set) {
                return Vec::new();
            }
            let path = set("PATH").unwrap_or_default();
            let folders: Vec<_> = env::split_paths(&path)
                .filter(|folder| folder.is_absolute())
                .collect();
            LINUX_NAMES
                .iter()
                .flat_map(|name| folders.iter().map(move |folder| folder.join(name)))
                .collect()
        }
        Platform::MacOs => {
            let home = set("HOME").map(|home| PathBuf::from(home).join("Applications"));
            let folders: Vec<_> = [Some(PathBuf::from("/Applications")), home]
                .into_iter()
                .flatten()
                .collect();
            MAC_BUNDLES
                .iter()
                .flat_map(|name| {
                    let program = format!("{name}.app/Contents/MacOS/{name}");
                    folders.iter().map(move |folder| folder.join(&program))
                })
                .collect()
        }
        Platform::Windows => {
            let folders: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(set)
                .map(PathBuf::from)
                .collect();
            WINDOWS_PROGRAMS
                .iter()
                .flat_map(|program| folders.iter().map(move |folder| folder.join(program)))
                .collect()
        }
    }
}

fn is_usable(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|real| {
        is_program(&real)
            && !is_sandboxed(path)
            && !is_sandboxed(&real)
            && !starts_a_sandbox(&real).unwrap_or(true)
    })
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::metadata(path).is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

fn is_sandboxed(path: &Path) -> bool {
    path.components().any(|part| {
        matches!(part, Component::Normal(name) if name == "snap" || name == "snapd" || name == "flatpak")
    })
}

fn starts_a_sandbox(path: &Path) -> io::Result<bool> {
    let mut start = Vec::new();
    File::open(path)?.take(4096).read_to_end(&mut start)?;
    let text = String::from_utf8_lossy(&start);
    Ok(text.starts_with("#!")
        && ["/snap/", "snap run", "flatpak run"]
            .iter()
            .any(|sign| text.contains(sign)))
}

fn prepare_profile(config_dir: &Path) -> Option<PathBuf> {
    let profile = std::path::absolute(config_dir.join(FOLDER)).ok()?;
    if fs::symlink_metadata(&profile).is_ok_and(|found| !found.is_dir()) {
        return None;
    }
    folder::prepare(&profile).ok()?;
    Some(profile)
}

fn arguments(platform: Platform, profile: &Path, link: &str) -> Vec<OsString> {
    let mut data_dir = OsString::from("--user-data-dir=");
    data_dir.push(profile);
    let mut arguments = vec![
        OsString::from(format!("--app={link}")),
        data_dir,
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-sync".into(),
        "--disable-extensions".into(),
        "--window-size=1280,860".into(),
    ];
    if platform == Platform::Linux {
        arguments.push("--class=adminer-instrument".into());
    }
    arguments
}

#[cfg(test)]
mod tests {
    use std::env::join_paths;

    use super::*;

    const LINK: &str = "http://127.0.0.1:7432/#code=abc";

    fn variables<'a>(values: &'a [(&str, OsString)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        }
    }

    fn found(
        platform: Platform,
        values: &[(&str, OsString)],
        there: &[PathBuf],
    ) -> Option<PathBuf> {
        find(platform, variables(values), |path| {
            there.iter().any(|one| one == path)
        })
    }

    #[test]
    fn knows_when_nobody_would_see_a_window() {
        let screen =
            |platform, values: &[(&str, OsString)]| is_local_screen(platform, variables(values));
        let display = ("DISPLAY", OsString::from(":0"));
        let remote = (
            "SSH_CONNECTION",
            OsString::from("192.0.2.1 50000 192.0.2.2 22"),
        );

        assert!(screen(Platform::Linux, std::slice::from_ref(&display)));
        assert!(screen(
            Platform::Linux,
            &[("WAYLAND_DISPLAY", "wayland-0".into())]
        ));
        assert!(!screen(Platform::Linux, &[("DISPLAY", OsString::new())]));
        assert!(!screen(Platform::Linux, &[display, remote.clone()]));
        assert!(screen(Platform::MacOs, &[]));
        assert!(!screen(Platform::MacOs, std::slice::from_ref(&remote)));
    }

    #[test]
    fn looks_for_chrome_first_in_every_folder_of_the_path() {
        let root = env::temp_dir();
        let (first, second) = (root.join("first"), root.join("second"));
        let values = [
            ("DISPLAY", ":0".into()),
            ("PATH", join_paths([&first, &second]).unwrap()),
        ];
        let there = [first.join("brave-browser"), second.join("chromium")];

        assert_eq!(
            found(Platform::Linux, &values, &there),
            Some(second.join("chromium"))
        );
        let chrome = second.join("google-chrome-stable");
        let there = [&there[..], std::slice::from_ref(&chrome)].concat();
        assert_eq!(found(Platform::Linux, &values, &there), Some(chrome));
        assert_eq!(found(Platform::Linux, &values, &[]), None);
    }

    #[test]
    fn opens_no_window_on_linux_without_a_display() {
        let folder = env::temp_dir();
        let path = ("PATH", join_paths([&folder]).unwrap());
        let there = [folder.join("google-chrome")];

        assert_eq!(
            found(Platform::Linux, std::slice::from_ref(&path), &there),
            None
        );
        let empty = [path.clone(), ("DISPLAY", OsString::new())];
        assert_eq!(found(Platform::Linux, &empty, &there), None);
        let wayland = [path, ("WAYLAND_DISPLAY", "wayland-0".into())];
        assert!(found(Platform::Linux, &wayland, &there).is_some());
    }

    #[test]
    fn looks_into_both_application_folders_of_macos() {
        let values = [("HOME", OsString::from("/Users/ann"))];
        let edge = PathBuf::from("/Users/ann/Applications")
            .join("Microsoft Edge.app/Contents/MacOS/Microsoft Edge");
        let brave =
            PathBuf::from("/Applications").join("Brave Browser.app/Contents/MacOS/Brave Browser");

        let there = [brave, edge.clone()];
        assert_eq!(found(Platform::MacOs, &values, &there), Some(edge));
    }

    #[test]
    fn takes_edge_last_on_windows() {
        let values = [
            ("ProgramFiles", OsString::from("programs")),
            ("ProgramFiles(x86)", OsString::from("programs-x86")),
            ("LOCALAPPDATA", OsString::from("local")),
        ];
        let edge = PathBuf::from("programs-x86").join("Microsoft/Edge/Application/msedge.exe");
        let chrome = PathBuf::from("local").join("Google/Chrome/Application/chrome.exe");

        assert_eq!(
            found(Platform::Windows, &values, std::slice::from_ref(&edge)),
            Some(edge.clone())
        );
        assert_eq!(
            found(Platform::Windows, &values, &[edge, chrome.clone()]),
            Some(chrome)
        );
    }

    #[test]
    fn gives_the_browser_a_folder_of_its_own_and_only_the_link() {
        let profile = Path::new("/home/ann/my config/window");

        let all = arguments(Platform::Linux, profile, LINK);

        assert_eq!(
            all,
            [
                "--app=http://127.0.0.1:7432/#code=abc",
                "--user-data-dir=/home/ann/my config/window",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-extensions",
                "--window-size=1280,860",
                "--class=adminer-instrument",
            ]
        );
        assert!(
            !all.iter()
                .any(|one| one.to_string_lossy().contains("token="))
        );
        assert_eq!(arguments(Platform::MacOs, profile, LINK), all[..7]);
        assert_eq!(arguments(Platform::Windows, profile, LINK), all[..7]);
    }

    #[test]
    fn creates_the_folder_private() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");

        let profile = prepare_profile(&config).unwrap();

        assert_eq!(profile, config.join("window"));
        assert!(profile.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mode = fs::metadata(&profile).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[test]
    fn refuses_a_folder_that_cannot_be_created() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("window"), "").unwrap();

        assert_eq!(prepare_profile(dir.path()), None);
        assert_eq!(prepare_profile(&dir.path().join("window")), None);
    }

    #[cfg(unix)]
    mod on_unix {
        use std::os::unix::fs::{PermissionsExt, symlink};

        use super::*;

        fn program(path: &Path, content: &str) {
            fs::write(path, content).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn on_display(folder: &Path) -> [(&'static str, OsString); 2] {
            [("DISPLAY", ":99".into()), ("PATH", folder.into())]
        }

        #[test]
        fn refuses_a_symlinked_folder() {
            let dir = tempfile::tempdir().unwrap();
            let other = tempfile::tempdir().unwrap();
            symlink(other.path(), dir.path().join("window")).unwrap();

            assert_eq!(prepare_profile(dir.path()), None);
        }

        #[test]
        fn skips_browsers_from_snap_and_flatpak() {
            let dir = tempfile::tempdir().unwrap();
            let at = |name: &str| dir.path().join(name);
            fs::create_dir(at("snap")).unwrap();
            program(&at("snap/chromium"), "");
            symlink(at("snap/chromium"), at("from-snap")).unwrap();
            program(
                &at("snap-script"),
                "#!/bin/sh\nexec /snap/bin/chromium \"$@\"\n",
            );
            program(
                &at("flatpak-script"),
                "#!/bin/sh\nexec flatpak run org.chromium.Chromium\n",
            );
            program(
                &at("wrapper"),
                "#!/bin/bash\nexec \"$HERE/chrome\" \"$@\"\n",
            );
            fs::write(at("not-a-program"), "").unwrap();

            for name in [
                "snap/chromium",
                "from-snap",
                "snap-script",
                "flatpak-script",
                "not-a-program",
                "missing",
            ] {
                assert!(!is_usable(&at(name)), "{name}");
            }
            assert!(is_usable(&at("wrapper")));
        }

        #[test]
        fn leaves_the_link_to_the_usual_browser_when_no_window_can_open() {
            let dir = tempfile::tempdir().unwrap();
            let programs = dir.path().join("bin");
            fs::create_dir(&programs).unwrap();
            let open = || {
                open_on(
                    Platform::Linux,
                    variables(&on_display(&programs)),
                    dir.path(),
                    LINK,
                )
            };

            assert!(!open());
            program(&programs.join("google-chrome"), "#!/nowhere/sh\n");
            assert!(!open());
        }

        #[test]
        fn opens_the_window_when_the_browser_starts() {
            let dir = tempfile::tempdir().unwrap();
            symlink("/bin/sh", dir.path().join("google-chrome")).unwrap();

            assert!(open_on(
                Platform::Linux,
                variables(&on_display(dir.path())),
                dir.path(),
                LINK,
            ));
        }
    }
}
