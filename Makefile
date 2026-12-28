SHELL := /usr/bin/env bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := help
MAKEFLAGS += --no-print-directory

export COREPACK_ENABLE_DOWNLOAD_PROMPT := 0
export NVM_DIR ?= $(HOME)/.nvm

API_PORT ?= 7432
UI_PORT ?= 7433
API_CLIENT := ui/src/client/api/generated
ARCH := $(subst arm64,aarch64,$(shell uname -m))
MUSL_TARGET := $(ARCH)-unknown-linux-musl
RELEASE_BIN := adminer-instrument-linux-$(ARCH)
MUSL_IMAGE := rust:alpine
MUSL_CACHE := adminer-instrument-musl-cache
INSTALL_DIR := $(HOME)/.local/bin

USE_NODE := wanted="$$(tr -d 'v[:space:]' < .nvmrc)"; \
	case "$$(node -v 2>/dev/null || true)." in \
		"v$$wanted."*) ;; \
		*) if [ -s "$$NVM_DIR/nvm.sh" ]; then \
				source "$$NVM_DIR/nvm.sh" --no-use; nvm use --silent > /dev/null; \
			else echo "Node $$wanted is required, run: make setup" >&2; exit 1; fi ;; \
	esac;
UI := $(USE_NODE) cd ui && corepack pnpm

##@ Setup

.PHONY: setup
setup: ## Prepare a new machine: Rust target, Node, dependencies, API client, Git hook
	@./setup.sh

.PHONY: doctor
doctor: ## Show the versions of the tools in use
	@printf 'rustc  %s\n' "$$(rustc --version 2>/dev/null || echo missing)"
	@printf 'cargo  %s\n' "$$(cargo --version 2>/dev/null || echo missing)"
	@printf 'musl   %s\n' "$$(rustup target list --installed 2>/dev/null | grep -x '$(MUSL_TARGET)' || echo 'missing, run: make setup')"
	@$(USE_NODE) printf 'node   %s (.nvmrc: %s)\n' "$$(node -v)" "$$wanted"
	@printf 'pnpm   %s\n' "$$($(UI) --version 2>/dev/null || echo 'missing, run: make setup')"

##@ Development

.PHONY: dev
dev: ## Run the server and Vite together (API_PORT=7432 UI_PORT=7433), Ctrl+C stops both
	@$(USE_NODE) \
	cargo build --quiet --package adminer-instrument; \
	ADMINER_INSTRUMENT_TOKEN="$$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"; \
	export ADMINER_INSTRUMENT_TOKEN API_PORT=$(API_PORT) UI_PORT=$(UI_PORT); \
	set -m; \
	target/debug/adminer-instrument --port "$$API_PORT" --no-open < /dev/null & server=$$!; \
	(cd ui && exec corepack pnpm dev) < /dev/null & vite=$$!; \
	set +m; \
	stop() { trap - EXIT INT TERM; kill -- "-$$server" "-$$vite" 2>/dev/null || true; wait || true; }; \
	trap stop EXIT; \
	trap 'stop; exit 0' INT TERM; \
	while kill -0 "$$server" 2>/dev/null && kill -0 "$$vite" 2>/dev/null; do sleep 0.5; done; \
	echo "The server or Vite has stopped, see the messages above." >&2; \
	exit 1

.PHONY: api
api: ## Generate docs/api.json and the TypeScript client
	@document="$$(cargo run --quiet --package adminer-instrument -- openapi)"; \
	printf '%s\n' "$$document" > docs/api.json
	@$(UI) api:gen

.PHONY: api-check
api-check: ## Fail when docs/api.json or the TypeScript client is out of date
	@checksums() { find docs/api.json $(API_CLIENT) -type f -exec cksum {} + 2>/dev/null | sort; }; \
	before="$$(checksums || true)"; \
	$(MAKE) api; \
	after="$$(checksums)"; \
	if [ "$$before" != "$$after" ]; then \
		diff <(echo "$$before") <(echo "$$after") >&2 || true; \
		echo "The API files were out of date and have been regenerated. Commit them." >&2; \
		exit 1; \
	fi

##@ Quality

.PHONY: fmt
fmt: ## Format Rust and the UI
	@cargo fmt --all
	@$(UI) format

.PHONY: fmt-check
fmt-check: ## Check the format of Rust and the UI
	@cargo fmt --all --check
	@$(UI) format:check

.PHONY: lint
lint: ## Run clippy, ESLint and tsc
	@cargo clippy --workspace --all-targets --locked -- -D warnings
	@$(UI) lint
	@$(UI) typecheck

.PHONY: test
test: ## Run the Rust and UI tests
	@cargo test --workspace --locked
	@$(UI) test

.PHONY: test-db
test-db: ## Run the database and SSH tests against temporary containers
	@crates/drivers/tests/with-postgres.sh cargo test --locked --package ig-drivers --package ig-server --test postgres --test databases --test rows --test structure --test alter --test query --test transfer --test archive
	@crates/drivers/tests/with-mysql.sh cargo test --locked --package ig-drivers --package ig-server --test mysql
	@MYSQL_IMAGE=mariadb:11 MYSQL_TLS=off MYSQL_SQL_MODE=ANSI_QUOTES,NO_BACKSLASH_ESCAPES \
		crates/drivers/tests/with-mysql.sh cargo test --locked --package ig-drivers --package ig-server --test mysql
	@crates/drivers/tests/with-redis.sh cargo test --locked --package ig-drivers --package ig-server --test redis
	@crates/tunnel/tests/with-ssh.sh cargo test --locked --package ig-tunnel --package ig-server --test ssh

.PHONY: check
check: fmt-check lint test api-check ## Run the format, lint, test and API checks

.PHONY: precommit
precommit: ## Run check when the staged files belong to the Rust app
	@if git diff --cached --quiet -- Cargo.toml Cargo.lock rust-toolchain.toml .nvmrc Makefile crates ui docs/api.json; then \
		echo "No staged file belongs to the Rust app, skipping make check."; \
	else $(MAKE) check; fi

##@ Release

.PHONY: build
build: ## Build the static Linux file for this processor with the UI inside, into dist/
	@$(UI) build
	@mkdir -p dist
	@if command -v musl-gcc > /dev/null; then \
		cargo build --release --locked --package adminer-instrument --target $(MUSL_TARGET); \
		install -m 755 target/$(MUSL_TARGET)/release/adminer-instrument dist/$(RELEASE_BIN); \
	elif command -v docker > /dev/null; then \
		echo "musl-gcc is missing, building in a $(MUSL_IMAGE) container"; \
		docker run --rm --platform linux/$(ARCH) --workdir /src \
			--volume "$(CURDIR):/src:ro" --volume "$(CURDIR)/dist:/dist" --volume $(MUSL_CACHE):/cache \
			--env CARGO_BUILD_JOBS --env CARGO_HOME=/cache/cargo --env CARGO_TARGET_DIR=/cache/target \
			$(MUSL_IMAGE) sh -euc "export RUSTUP_TOOLCHAIN=\$$RUST_VERSION; \
				cargo build --release --locked --package adminer-instrument; \
				install -o $$(id -u) -g $$(id -g) -m 755 /cache/target/release/adminer-instrument /dist/$(RELEASE_BIN)"; \
	else \
		echo "make build needs musl-gcc (package musl-tools) or Docker" >&2; exit 1; \
	fi
	@headers="$$(readelf --program-headers --wide dist/$(RELEASE_BIN))"; \
	if grep -q INTERP <<< "$$headers"; then \
		echo "dist/$(RELEASE_BIN) is not static" >&2; exit 1; fi
	@cd dist && sha256sum $(RELEASE_BIN) > SHA256SUMS.txt
	@ls -lh dist/$(RELEASE_BIN)

.PHONY: licenses
licenses: ## Write the licences of the parts from others to dist/THIRD-PARTY-LICENSES.txt
	@$(USE_NODE) python3 packaging/third_party_licenses.py dist/THIRD-PARTY-LICENSES.txt

.PHONY: install
install: ## Copy the built file to ~/.local/bin/adminer-instrument
	@[ -f dist/$(RELEASE_BIN) ] || { echo "dist/$(RELEASE_BIN) is missing, run: make build" >&2; exit 1; }
	@mkdir -p "$(INSTALL_DIR)"
	@install -m 755 dist/$(RELEASE_BIN) "$(INSTALL_DIR)/.adminer-instrument.new"
	@mv -f "$(INSTALL_DIR)/.adminer-instrument.new" "$(INSTALL_DIR)/adminer-instrument"
	@"$(INSTALL_DIR)/adminer-instrument" --version

.PHONY: clean
clean: ## Remove target/, dist/ and ui/dist/
	@rm -rf target dist ui/dist

##@ Help

.PHONY: help
help: ## Show this list
	@awk 'BEGIN {FS = ":.*## "; printf "\nUsage: make \033[36m<target>\033[0m\n"} \
		/^##@/ { printf "\n\033[1m%s\033[0m\n", substr($$0, 5) } \
		/^[a-zA-Z0-9_-]+:.*## / { printf "  \033[36m%-10s\033[0m %s\n", $$1, $$2 }' $(MAKEFILE_LIST)
	@echo
