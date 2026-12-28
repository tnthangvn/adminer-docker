# Adminer Instrument

English | [Tiếng Việt](README.vi.md)

A database manager that runs on your own machine. It is one file with the interface inside: download it, run it, and it opens in a window of its own or in your browser. It works with PostgreSQL, MySQL, MariaDB, SQLite and Redis. It connects directly or through SSH. You do not need Docker, Node.js or an `ssh` program.

![Browsing a table](docs/images/data.png)

With PostgreSQL, MySQL, MariaDB and SQLite you can:

- browse, filter and edit rows,
- create and change tables,
- see how tables are related on a diagram: each relation has its own colour, point at a line to follow it, click a table to see only the tables it is linked to,
- run SQL, with or without a database chosen (with SQLite always in the file you opened),
- import and export data,
- create and delete databases (not with SQLite).

With Redis you can browse and edit keys, set when they expire, and run commands.

## Install

There are builds for Linux x64 and arm64, macOS on Apple silicon, and Windows x64. The Linux file is about 15 MB, needs no library from the system, and uses about 11 MB of memory when idle.

Releases are built on a Linux x64 machine, so from 1.4.0 on they have the Linux x64 file only. On the other systems, install [version 1.3.0](#upgrade).

### Linux and macOS

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh
```

If you have no `curl`, use `wget`:

```sh
wget -qO- https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh
```

The script downloads the latest release, checks its SHA-256 checksum and puts the app in `~/.local/bin/adminer-instrument`. It does not need `sudo` and does not change your shell settings. If `~/.local/bin` is not in your `PATH`, it shows the line to add.

On Linux the script also adds **Adminer Instrument** to your applications menu. macOS has no icon yet: [start the app in the terminal](#run).

### Windows

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1 | iex
```

This puts the app in `%LOCALAPPDATA%\Programs\adminer-instrument\adminer-instrument.exe`. It also adds **Adminer Instrument** to the Start menu. You do not need administrator rights.

### By hand

Get the file for your system and `SHA256SUMS.txt` from the [releases page](https://github.com/tnthangvn/adminer-docker/releases/latest). Put them in the same folder and open a terminal there.

| System | File |
| --- | --- |
| Linux x64 | `adminer-instrument-linux-x86_64` |
| Linux arm64 | `adminer-instrument-linux-aarch64` |
| macOS, Apple silicon | `adminer-instrument-macos-aarch64` |
| Windows x64 | `adminer-instrument-windows-x86_64.exe` |

Linux (on arm64, use the name of that file):

```sh
sha256sum --check --ignore-missing SHA256SUMS.txt
chmod +x adminer-instrument-linux-x86_64
mkdir -p ~/.local/bin
mv -f adminer-instrument-linux-x86_64 ~/.local/bin/adminer-instrument
```

macOS:

```sh
shasum -a 256 --check --ignore-missing SHA256SUMS.txt
chmod +x adminer-instrument-macos-aarch64
mkdir -p ~/.local/bin
mv -f adminer-instrument-macos-aarch64 ~/.local/bin/adminer-instrument
```

Go on only when the first command answers `OK`.

Windows: compare the result of this command with the line in `SHA256SUMS.txt`. Upper and lower case do not matter. If they are the same, open the file. You can keep it in any folder.

```powershell
(Get-FileHash adminer-instrument-windows-x86_64.exe).Hash
```

Installing by hand does not add an icon to the menu.

### Warnings about an unsigned file

The files are not signed with a paid certificate, so your system may warn you about a file you downloaded with a browser. Check the checksum first, then:

- **Windows:** in the blue SmartScreen window, choose **More info**, then **Run anyway**.
- **macOS:** remove the download mark, then start the app again:

  ```sh
  xattr -d com.apple.quarantine ~/.local/bin/adminer-instrument
  ```

## Upgrade

Run the install command again. Your saved profiles stay.

If the app is running, the script switches it to the new version. The app first finishes what it is doing, such as an import. Then it starts again with the same options, on the same port and with the same link, so an open window keeps working. If the work takes long, the script does not wait for it: the app changes when the work is done. Only a [service](#as-a-service-on-linux) has a limit: 90 seconds to finish its work.

Version 1.3.0 and older cannot do this. The script stops such an app and starts the new version without the options you gave, such as `--port`. If you used any, [stop the app](#run) and start it with them again. A [service](#as-a-service-on-linux) keeps its options.

If you installed by hand, download the new file, do the same steps again, and run:

```sh
adminer-instrument restart
```

On Windows, stop the app before you replace its file, then start it again.

To install a chosen version, on Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh -s -- --version 1.4.0
```

On Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1))) -Version 1.3.0
```

## Uninstall

These commands stop the app, remove it and its icon, and **keep** your saved profiles.

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh -s -- --uninstall
```

Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1))) -Uninstall
```

To **delete** the saved profiles, their key and the `window` folder as well, add `--purge` after `--uninstall` (Windows: `-Purge` after `-Uninstall`). The script asks first, because they cannot be recovered.

By hand: [stop the app](#run) and delete its file (`rm ~/.local/bin/adminer-instrument`). If the script installed it on Linux, also delete `~/.local/share/applications/adminer-instrument.desktop` and `~/.local/share/icons/hicolor/scalable/apps/adminer-instrument.svg`. To delete the profiles too, delete [the folder with your data](#where-your-data-is-stored).

## Run

Open **Adminer Instrument** from the menu:

- **Linux:** the app opens, without a terminal. To stop it, right-click the icon and choose **Quit**, or run `adminer-instrument quit`.
- **Windows:** the app opens together with a console window. Close that console window to stop the app.

Or start it in a terminal, on macOS too:

```sh
adminer-instrument
```

The app opens and prints its link in the terminal. Keep the terminal open while you work. Press Ctrl+C to stop.

### The window of the app

With Chrome, Chromium, Edge, Brave or Vivaldi installed, the app opens in a window of its own, without tabs or an address bar. That window is a separate copy of the browser: it has its own profile in the `window` folder next to your saved connections, without your extensions, sync, cookies or history, and closing your usual browser does not close it. The app looks for them in that order, on Windows Edge last.

Without one of them, the app opens in your default browser. That is also what happens with Firefox or Safari only, with a browser installed as a snap or a flatpak (which cannot use a hidden folder such as this one), and on Linux without a display. To use your usual browser anyway, open the link printed in the terminal.

If the app is already running, also [as a service](#as-a-service-on-linux), the icon and `adminer-instrument` without options open that one instead of starting a second one. If its file was replaced by another version, it restarts first to use that version. With any of the options for starting the app, such as `--port`, a new one starts.

The link contains an access token, which is new each time you start the app. Do not share it.

| Option | What it does |
| --- | --- |
| `quit` | Stop the app that is running |
| `restart` | Restart the app that is running, to use a new version. It keeps its options, port and link |
| `--port 8000` | Use this port. Without it the app uses 7432, or a free port when 7432 is busy |
| `--no-open` | Do not open the browser, only print the link |
| `--listen 0.0.0.0` | Let [other machines](#use-it-from-other-machines) open the app. Without it the app uses 127.0.0.1 |
| `--host-name db.example.com` | Accept this name in the address, for a reverse proxy. You can repeat it |
| `--password-file path` | Read the access password from this file |
| `--sqlite-folder path` | Allow SQLite files in this folder when other machines can open the app. You can repeat it |
| `--version` | Show the version |
| `--help` | Show all options |

## Where your data is stored

Your saved profiles stay on the machine that runs the app.

| System | Folder |
| --- | --- |
| Linux | `~/.config/adminer-instrument` |
| macOS | `~/Library/Application Support/adminer-instrument` |
| Windows | `%APPDATA%\adminer-instrument` |

| File | What it holds |
| --- | --- |
| `profiles.enc` | Your saved connections and passwords, encrypted with AES-256-GCM |
| `master.key` | The key that decrypts them, created the first time it is needed |
| `running`, `running.lock` | Where the running app is, so that a second start can open it. No need to back them up |
| `window/` | The browser profile of [the window of the app](#the-window-of-the-app): theme, language, history of the SQL page, names of the databases opened last, column layout and the browser's own files. The app puts no saved database password in it. If the browser offers to remember a password you typed and you accept, the browser keeps it here |

- **Back up, or move to another machine:** stop the app and copy `profiles.enc` and `master.key`. One without the other is useless.
- **If you lose `master.key`,** the profiles cannot be read again. The app then offers **Start over**: you get an empty list, and the old file is kept under another name.
- **Do not want passwords saved?** Clear **Save passwords** in the profile. The app then asks when you connect.
- **Another folder:** set `ADMINER_INSTRUMENT_HOME` before you start the app.

The theme, the language, the view settings, the history of the SQL page and the names of the databases opened last are kept by the browser that shows the app: in `window/` for the window of the app, otherwise in your browser. They do not carry over from one to the other, so the first time the window opens it starts with the default settings and an empty history.

## SSH

Choose **Through SSH** in the connection form when only another machine can reach the database. **Server** is then the address as that machine sees it, for example `localhost:5432`.

You can sign in with:

- the keys and the agent that `~/.ssh/config` points to,
- another key, with a passphrase if it has one,
- a password.

The app lists the hosts in `~/.ssh/config`. It understands `Include`, `HostName`, `User`, `Port`, `IdentityFile`, `IdentitiesOnly`, `IdentityAgent`, `ProxyJump`, `ProxyCommand`, and `Match` with `all`, `host`, `originalhost`, `user` or `localuser`.

The first time you connect to a host, the app shows its fingerprint and asks if you trust it. It uses the same `~/.ssh/known_hosts` file as `ssh`. If the key of a known host changes, the app refuses to connect.

When the tunnel or the database connection drops, the app connects again by itself if the profile has its passwords saved.

## Use it from other machines

By default only the machine that runs the app can open it. Often you do not need more: run the app on your own machine and connect to the database [through SSH](#ssh).

### Through an SSH tunnel

This is the safest way, and it needs no access password. Start the app on the server:

```sh
adminer-instrument --no-open --port 7432
```

Forward the port from your own machine. The port must be the same on both sides:

```sh
ssh -L 7432:127.0.0.1:7432 you@your-server
```

Then open the link that the app printed on the server.

### With an access password

To open the app from a phone or another computer, set an access password of at least 12 characters and choose the address to listen on:

```sh
read -rs ADMINER_INSTRUMENT_PASSWORD && export ADMINER_INSTRUMENT_PASSWORD
adminer-instrument --no-open --listen 0.0.0.0
```

After the first line, type the password and press Enter. It is not shown and not kept in the shell history. Without a password the app does not start.

The app prints the addresses that other devices can open. They ask for the access password.

> **Before you do this:**
>
> - Everyone with the access password can use all saved profiles, see their passwords, and use the SSH keys that the account running the app can read.
> - The app speaks plain HTTP. Anyone on the network in between can read what is sent, including passwords. On a network you do not trust, use the SSH tunnel or a [reverse proxy with TLS](#behind-a-reverse-proxy).

SQLite files can be opened only from the folders you give with `--sqlite-folder`.

A session ends after 12 hours without use, when you log out, or when the app stops. After 5 wrong passwords from one address, that address has to wait: 30 seconds at first, up to 15 minutes. There is also a limit for all addresses together.

### As a service on Linux

This keeps the app running with systemd, also after a restart of the machine. First put the access password in a file that only you can read. Type the password after the second line and press Enter:

```sh
mkdir -p ~/.config/systemd/user
(umask 077; read -rs password && printf '%s' "$password" > ~/.config/adminer-instrument-password)
```

Save this as `~/.config/systemd/user/adminer-instrument.service`:

```ini
[Unit]
Description=Adminer Instrument

[Service]
ExecStart=%h/.local/bin/adminer-instrument --no-open --port 7432 --listen 0.0.0.0 --password-file %h/.config/adminer-instrument-password
Restart=on-failure

[Install]
WantedBy=default.target
```

Start it. The last line lets it run while you are not logged in:

```sh
systemctl --user daemon-reload
systemctl --user enable --now adminer-instrument
sudo loginctl enable-linger "$USER"
```

- See its messages: `journalctl --user -u adminer-instrument`
- After an upgrade: the install script restarts the service. If you installed by hand, run `systemctl --user restart adminer-instrument`. The app first finishes its running work, such as an import. After 90 seconds systemd ends the app, also when the work is not done. Version 1.3.0 and older stop at once.
- Before you uninstall: `systemctl --user disable --now adminer-instrument`, then delete the service file and the password file.

### Behind a reverse proxy

The app can be opened by IP address. To open it by name, give that name with `--host-name`. When the proxy runs on the same machine, leave out `--listen` so that nobody can go around it:

```sh
adminer-instrument --no-open --port 7432 --host-name db.example.com --password-file ~/.config/adminer-instrument-password
```

For nginx, put this in the `server` block that has your certificate:

```nginx
location / {
    proxy_pass http://127.0.0.1:7432;
    proxy_set_header Host $http_host;
    proxy_read_timeout 1h;
    client_max_body_size 0;
}
```

`proxy_read_timeout` is for long queries, which nginx otherwise cuts off after 60 seconds. `client_max_body_size 0` allows large files when you import.

The app does not trust `X-Forwarded-For`, so behind a proxy all visitors share one limit for wrong passwords.

## Supported databases

| Database | Tested with | What to enter as Server |
| --- | --- | --- |
| PostgreSQL | 16, 17, 18 | `host:5432` |
| MySQL | 5.7, 8.4 | `host:3306` |
| MariaDB | 10.6, 11 | `host:3306` |
| SQLite | the version inside the app | the full path of an existing file, for example `~/data/app.db`, or `C:\data\app.db` on Windows |
| Redis | 7 | `host:6379`, or `rediss://host:6379` for TLS |
| Valkey | 8 | the same as Redis |

Other versions may work, but have not been tried.

## Not there yet, and limits

| Topic | What to know |
| --- | --- |
| No screen for it, use the SQL page | Rename a database. List or stop processes. Create or change views, triggers, checks, functions, procedures, sequences, types and events. Users and privileges. Server variables and status. Copy, check or repair a table. Group rows. Change or delete every row that matches a filter |
| Changing a table | No fields for engine, collation, partitions, the next auto increment value, the order of columns, or FULLTEXT, SPATIAL and partial indexes. Use the SQL page |
| Missing | Clone several rows at once. Pick a foreign key value from a list. Compare rows. Edit several cells and save them together. Import a file that is on the server. Export several databases at once, as XML or as bz2. Login links with the details filled in |
| Not supported | Other databases, plugins, a Docker image, languages other than English and Vietnamese |
| TLS to the database | The connection is encrypted, but the certificate is not checked. See [Security](#security) |
| Access password | A session ends after 12 hours without use. What you were typing is then lost |
| Export | The `.sql` file has no owners, privileges or definers. The top of the file lists what was left out. PostgreSQL data is written as `COPY`, not `INSERT` |
| Export a `.dump` file | From PostgreSQL only: one or more tables, a schema or the whole database, restored by this app or by `pg_restore` 12 and newer. It has no owners, privileges, roles, tablespaces, user mappings, publications, subscriptions, custom languages and foreign data wrappers, database settings and rows of foreign tables. Large objects are only in an export of the whole database. The form lists what is left out before you start |
| Import a `.dump` file | Files of `pg_dump -Fc`, into PostgreSQL. Tested with files from PostgreSQL 9.6, 10, 11, 12, 14, 16, 17 and 18. It restores into the open database, without owners, privileges, tablespaces and planner statistics. Not supported: `.tar` files and folders of `pg_dump` |
| Results of the SQL page | At most 10,000 rows for each statement |
| Files in a cell | At most 64 MB |
| MySQL and MariaDB: undo | The server saves changes to the structure at once, such as `CREATE TABLE`. They stay, even when you run everything in one transaction and it fails. Tables without transactions, such as MyISAM and MEMORY, keep every change |
| MySQL and MariaDB: large files | The server refuses a file larger than its `max_allowed_packet` |
| MySQL and MariaDB: accounts | Accounts that use `sha256_password` or `parsec` cannot log in. `caching_sha2_password`, the default of MySQL 8, and `ed25519` of MariaDB work |
| MySQL before 8.0.18 | There is no **Explain analyze** |
| SQLite | There is no read-only mode. The app does not create new files, and opens files only on the machine it runs on, not through SSH |
| Redis | Values longer than 64 KB cannot be edited. Messages in a stream can be added and removed, not changed. The app does not follow keys to other servers of a Redis Cluster |
| SSH | `Match exec` in `~/.ssh/config` is not supported: the app skips that block and says so in the terminal. Hosts that ask for a one-time code do not work |
| Linux arm64, Windows and macOS | The last files are those of 1.3.0. No person has used the Windows and macOS files yet. Please [report problems](https://github.com/tnthangvn/adminer-docker/issues) |
| Icon on macOS | There is none yet. Start the app in the terminal |
| Browsers | Tested in Chromium. Firefox, Safari and real phones have not been tried |

## Security

- The app listens on `127.0.0.1` only, unless you [choose another address](#use-it-from-other-machines), which needs an access password.
- Every request for data needs the access token or a session opened with the access password. The link with the token works only on the machine that runs the app, or through an SSH tunnel to it.
- The app does not write passwords to its log, to a link or to browser storage. The SQL page leaves statements that look like they contain a password out of its history.
- The encrypted file protects your passwords when only that file leaks, for example from a backup. It does not protect them from someone who can already use your account on this machine, because the key is stored there too.
- With PostgreSQL, MySQL and MariaDB the app uses TLS when the server offers it, like `sslmode=prefer`. With Redis it uses TLS when the address starts with `rediss://`. The certificate is not checked, so someone in between can pretend to be the server. To be sure, connect through SSH.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| `adminer-instrument: command not found` | Add `~/.local/bin` to your `PATH`, or run `~/.local/bin/adminer-instrument` |
| "Open the app from its link" | The app was restarted, so the old link no longer works. Open the app from its icon again, or open the link in the terminal |
| "This address is not allowed" | You opened the app by a name or a port it does not know. Use the link in the terminal, or start the app with `--host-name` |
| "Too many wrong passwords" | Wait for the time shown, or restart the app |
| `port 7432 is already in use` | Stop the other program, or choose another port with `--port` |
| The window or the browser does not open | Open the printed link yourself |
| "The key of this SSH host has changed" | Ask the owner of the host why. If the change is expected, remove the old key with `ssh-keygen -R your-host`, or `ssh-keygen -R '[your-host]:2222'` when the port is not 22 |
| "Could not load the saved connections" | Put the right `master.key` back, or choose **Start over** |
| PostgreSQL says a database "is being accessed by other users" when you rename or drop it on the SQL page | The app closes its own idle connections before it runs such a statement, so another program has the database open, or a statement of yours is still running there. You also cannot rename or drop the database the statement runs on: open **Run SQL** on the list of databases and choose another one. To delete it anyway, use the list, which can close the connections of others |
| The install script says the checksum is wrong | Nothing was installed. Run it again. If it happens again, [open an issue](https://github.com/tnthangvn/adminer-docker/issues) |

## Moving from the Docker image

This app replaces the `adminer-instrument` Docker image, which was built on Adminer and PHP. It does not read the settings or the volume of the image.

1. Before you remove the container, write down the connections and SSH hosts you use. The image cannot export passwords.
2. [Install](#install) the app where you will use it, and start it.
3. Enter each connection once and save it as a profile. Hosts in `~/.ssh/config` are listed on their own.
4. To share one app between several devices, [set an access password](#with-an-access-password).
5. Read [what is not there yet](#not-there-yet-and-limits). MongoDB is not supported any more.

The variables of the image do not work any more:

| Variable | Use instead |
| --- | --- |
| `ADMINER_DEFAULT_*`, `ADMINER_PERMANENT_KEY`, `ADMINER_SSH_PROFILES` | Saved profiles |
| `ADMINER_SSH_CONFIG_DIR`, `ADMINER_SSH_KEY`, `ADMINER_SSH_KNOWN_HOSTS`, `ADMINER_SSH_OPTS` | `~/.ssh` of the account that runs the app |
| `ADMINER_SSH_TUNNELS` and the other `ADMINER_SSH_*` | Nothing to set: the app opens a tunnel when you connect |
| `ADMINER_THEME` | The theme switch in the app |
| `ADMINER_PLUGINS*`, `ADMINER_DRIVERS`, `ADMINER_PASSWORDLESS`, `PHP_CLI_SERVER_WORKERS` | Nothing to set |

## Build from source

You need Git, Make, a C compiler, [rustup](https://rustup.rs) and Node.js 24. The Linux file also needs `musl-gcc` (package `musl-tools`) or Docker.

On Linux:

```sh
git clone https://github.com/tnthangvn/adminer-docker.git
cd adminer-docker
make setup
make build
make install
```

`make build` creates the file for your processor (x64 or arm64) in `dist/`, and `make install` copies it to `~/.local/bin`. It does not add an icon to the menu.

On macOS and Windows, run this in the folder of the project:

```sh
cd ui
corepack pnpm install --frozen-lockfile
corepack pnpm build
cd ..
cargo build --release --locked
```

The file is then in `target/release/`.

Run `make help` to see the other commands, and read [ARCHITECTURE.md](ARCHITECTURE.md) before you change the code.

## License

[Apache License 2.0](LICENSE). [NOTICE](NOTICE) names the work of others that this project uses. Every release has their licences in `THIRD-PARTY-LICENSES.txt`.
