# ==============================================================================
# Chapaty Template: Quick Actions
# ==============================================================================
# Usage: make <target>
#
# Targets:
#   setup	: One-time install (compiles the Rust release build)
#   run		: Runs the backtest and writes the HTML tearsheet
#   update	: Refreshes LLM prompts + tearsheet (pages and src/tearsheet.rs), bumps chapaty crate
#   check	: Runs fmt, clippy, and tests (./bin/pre-push.sh if present, else core checks)
#   doctor	: Validates required dependencies (Rust)
#   clean	: Removes build artifacts and reports
#   eject	: Deletes .github, deploy, bin, .dockerignore (optional, never automatic)
# ==============================================================================

.PHONY: setup run update check doctor clean eject

# Public repo used by `make update` to pull the latest prompts.
TEMPLATE_REPO ?= https://raw.githubusercontent.com/LenWilliamson/chapaty-template/refs/heads/main
# Keep build flags identical between `setup` and `run`
CARGO_RUSTFLAGS := -C target-cpu=native

setup: doctor
	@echo ">> Building chapaty in release mode (first run downloads and compiles ~6 min of deps)..."
	RUSTFLAGS="$(CARGO_RUSTFLAGS)" cargo build --release
	@echo ">> Setup complete. Run 'make run' to backtest."
	@echo ">> This repository also carries files only needed to maintain the template"
	@echo ">> itself (.github, deploy, bin, .dockerignore). Run 'make eject'"
	@echo ">> if you want them gone."

run:
	@AGENT="$$ACTIVE_AGENT"; \
	if [ -z "$$AGENT" ]; then \
		AGENT=$$(grep -E '^const ACTIVE_AGENT' src/main.rs \
		          | grep -oE 'ActiveAgent::[A-Za-z0-9_]+' \
		          | sed -E 's/ActiveAgent:://'); \
	fi; \
	AGENT=$$(printf '%s' "$${AGENT:-Demo}" | tr '[:upper:]' '[:lower:]'); \
	echo ">> Active agent: $$AGENT"; \
	echo ">> Running Chapaty backtest natively (target-cpu=native) with increased stack size of 64MiB..."; \
	RUSTFLAGS="$(CARGO_RUSTFLAGS)" RUST_MIN_STACK=67108864 RUST_BACKTRACE=1 cargo run --release
	@echo ">> Run completed."

update:
	@echo ">> [1/4] Syncing LLM prompts from $(TEMPLATE_REPO)..."
	@mkdir -p .ai
	curl -fsSL $(TEMPLATE_REPO)/AI.md                      -o AI.md
	curl -fsSL $(TEMPLATE_REPO)/.ai/agent-plan.md          -o .ai/agent-plan.md
	curl -fsSL $(TEMPLATE_REPO)/.ai/chapaty-api.md         -o .ai/chapaty-api.md
	curl -fsSL $(TEMPLATE_REPO)/.ai/rust-vibe-rules.md     -o .ai/rust-vibe-rules.md
	@echo ">> [2/4] Syncing tearsheet code and pages..."
	@mkdir -p visualization
	curl -fsSL $(TEMPLATE_REPO)/src/tearsheet.rs               -o src/tearsheet.rs
	curl -fsSL $(TEMPLATE_REPO)/visualization/dashboard.html   -o visualization/dashboard.html
	curl -fsSL $(TEMPLATE_REPO)/visualization/no-data.html     -o visualization/no-data.html
	curl -fsSL $(TEMPLATE_REPO)/visualization/error.html       -o visualization/error.html
	curl -fsSL $(TEMPLATE_REPO)/visualization/CHAPATY_VERSION  -o visualization/CHAPATY_VERSION
	@echo ">> [3/4] Updating Rust dependencies..."
	cargo update
	@echo ">> Pinning chapaty to the version the tearsheet pages were built for..."
	cargo update -p chapaty --precise "$$(cat visualization/CHAPATY_VERSION)"
	@echo ">> [4/4] Updating Makefile..."
	curl -fsSL $(TEMPLATE_REPO)/Makefile -o Makefile
	@echo ">> Update complete. If the Makefile itself changed, re-run 'make update' to apply new logic."

check:
	@if [ -x bin/pre-push.sh ]; then \
		echo ">> Running pre-push checks..."; \
		./bin/pre-push.sh; \
	else \
		echo ">> bin/pre-push.sh not found (removed by 'make eject'); running core checks instead..."; \
		cargo fmt --all -- --check && \
		cargo clippy --all-targets --all-features -- -D warnings && \
		cargo test --all-features --tests && \
		echo ">> Core checks passed."; \
	fi

doctor:
	@echo ">> Checking required dependencies..."
	@echo ""
	@MISSING=0; \
	REQUIRED_RUST=$$(grep -m1 '^rust-version' Cargo.toml | cut -d'"' -f2); \
	if command -v rustc > /dev/null 2>&1; then \
		HAVE_RUST=$$(rustc --version | awk '{print $$2}' | cut -d- -f1); \
		if [ -z "$$REQUIRED_RUST" ]; then \
			echo "  Rust:   $$(rustc --version)"; \
		elif awk -v have="$$HAVE_RUST" -v want="$$REQUIRED_RUST" 'BEGIN { \
			n = split(have, h, "."); m = split(want, w, "."); \
			for (i = 1; i <= 3; i++) { \
				hv = (i <= n ? h[i] + 0 : 0); wv = (i <= m ? w[i] + 0 : 0); \
				if (hv > wv) exit 0; if (hv < wv) exit 1; \
			} exit 0 }'; then \
			echo "  Rust:   $$(rustc --version) (OK, requires $$REQUIRED_RUST+)"; \
		else \
			echo "  Rust:   $$(rustc --version) (TOO OLD)"; \
			echo "            Requires Rust $$REQUIRED_RUST+ (rust-version in Cargo.toml). Update via: rustup update"; \
			MISSING=1; \
		fi; \
	else \
		echo "  Rust:   NOT FOUND"; \
		echo "            Install via: https://www.rust-lang.org/tools/install"; \
		MISSING=1; \
	fi; \
	echo ""; \
	if [ $$MISSING -eq 1 ]; then \
		echo "ERROR: One or more required dependencies are missing or outdated. See above."; \
		exit 1; \
	fi
	@echo ">> All required dependencies found."

clean:
	@echo ">> Cleaning Rust artifacts and reports..."
	cargo clean
	rm -rf reports chapaty/reports

# This is a separate target on purpose, and never runs as part of 'setup'. A
# maintainer of the template itself may re-run 'make setup' for reasons that
# have nothing to do with this cleanup, for example after 'make clean', and a
# destructive step hiding inside a routine target is how you lose work by
# accident. Deleting these files is something only a template user decides to
# do, once, on purpose, by typing this exact command.
eject:
	@echo ">> Removing template maintainer files: .github, deploy, bin, .dockerignore"
	@echo ">>   These only maintain the template itself: CI, the tearsheet sync and"
	@echo ">>   the container images for the hosted pipeline. You do not need any of"
	@echo ">>   them to write or run a strategy."
	rm -rf .github deploy bin .dockerignore
	@echo ">> Done. Your working copy no longer has them."
