# Architecture

One Rust program serves a JSON API and the built React interface. It listens on `127.0.0.1`, or on another address when there is an access password.

`app → server → (drivers, tunnel, store)`. `server`, `drivers` and `store` share the types in `core`. Drivers do not know about HTTP or SSH: `server` gives them a dialer that goes through the tunnel. The interface only uses the API.

| Path | What is there |
| --- | --- |
| `crates/app` | The program: options, address and port, access token and password, opening the app in a browser window of its own (`window.rs`), finding the app that is already running (`running.rs`), restarting it as a new version (`next_start.rs`), the embedded `ui/dist` |
| `crates/server/src/engine` | Router, access check, password sessions and the limit on wrong passwords, `Host` and `Origin` check, errors to JSON, OpenAPI document |
| `crates/server/src/containers` | One folder per feature: `routes.rs` for the API, `actions/` with one use case per file, `tasks/` for shared steps |
| `crates/drivers` | One module and one Cargo feature per database: `postgres`, `mysql` (also MariaDB), `sqlite`, `redis` (also Valkey). Shared parts are next to them: `transfer.rs` for import and export, `tls.rs`, `address.rs`, `common.rs` |
| `crates/tunnel` | SSH: `~/.ssh/config`, `known_hosts`, sign-in, jump hosts, `ProxyCommand`, opening tunnels again |
| `crates/store` | `master.key` and the encrypted `profiles.enc` |
| `crates/core` | Shared types, driver traits, error codes. No web or database code |
| `ui/src/pages` | One file per screen, routes are in `ui/src/app.tsx`. Redis has its own screens under `/r/` |
| `ui/src/ui` | Components: `primitives → molecules → organisms → templates` |
| `ui/src/client` | API access, hooks and logic without a screen |
| `ui/src/client/api/generated` | Generated API client, never edited by hand |
| `ui/messages/{en,vi}` | Every text on screen, in both languages |
| `docs/api.json` | Generated OpenAPI document |
| `packaging` | Install scripts for Linux, macOS and Windows, their test, and the script that lists the licences of the parts from others |
| `.github/workflows` | `ci.yml` checks pull requests and every push to `main`, `release.yml` builds and publishes a tag |

## Rules

- After changing a route or an API type, run `make api` and commit the generated files. `make check` fails when they are out of date.
- An error is a code such as `SSH.LOGIN_FAILED`. A new one needs a line in `crates/core/src/error.rs`, a status in `crates/server/src/engine/error.rs`, and its text in `ui/messages/en/errors.json` and `ui/messages/vi/errors.json`.
- What a database can do is in `Capabilities` (`crates/core/src/system.rs`). The interface hides the screens a database does not have.
- SQL is split into statements twice, in the driver and in the editor. MySQL and SQLite share their test cases: `crates/drivers/src/{mysql,sqlite}/split-cases.json`.
- A change to a table is shown first. It is applied only when the statements are still the ones the user saw.
- Passwords never go into logs, error messages, links, browser storage or `Debug` output. Only the reveal route returns a saved password.
- A new SSH host key is never trusted without asking.

## Commands

| Command | What it does |
| --- | --- |
| `make setup` | Prepare a new machine |
| `make dev` | Run the server and Vite together |
| `make check` | Format, lint, tests and API files. CI runs this, `make test-db`, the install tests and the builds |
| `make test-db` | Tests with real databases and SSH in temporary containers, needs Docker |
| `make build` | The static Linux file in `dist/` |
| `make licenses` | The licences of the parts from others, in `dist/THIRD-PARTY-LICENSES.txt` |
| `python3 packaging/test_install.py` | Test the install script with a temporary home folder. With `--binary target/debug/adminer-instrument` on Linux also that a running app is switched |
