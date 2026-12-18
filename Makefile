# Makefile for par-term
# Cross-platform terminal emulator frontend

.PHONY: help build build-debug run run-release run-error run-warn run-info run-debug run-trace release test check check-all typecheck clean fmt lint checkall checkall-ci ci with-local-core secret-scan install install-shell-integration completions-install install-acp acp-harness acp-smoke doc doc-open doc-check check-line-counts check-window-state-budget check-terminology check-nomux check-installer-ref bump-installer-ref check-published check-publish-graph docs-settings coverage test-fonts benchmark-shaping test-text-shaping bench-frame-path bundle bundle-install bundle-install-local-core run-bundle deploy grind-start grind-start-anthropic grind-start-zai grind-start-grok grind-start-codex grind-start-omp grind-stop grind-clean-logs

ACP_AGENT ?= claude-ollama.local
ACP_TIMEOUT ?= 45
ACP_IDLE_TIMEOUT ?= 6
ACP_TRANSCRIPT ?= /tmp/par-term-acp-harness.log
ACP_SMOKE_PROMPT ?= create a new background only shader that uses a procedural checker patern and has an effect that looks like its being pulled into some kind of vortex, then set that shader as the active shader

# Debug log path used by run-debug / run-trace targets.
# The app writes to std::env::temp_dir(), which is $TMPDIR when set — a
# /var/folders/... path on macOS — and /tmp otherwise. Hardcoding /tmp made
# `make tail-log` watch a file that never appears on macOS.
DEBUG_LOG := $(patsubst %/,%,$(if $(TMPDIR),$(TMPDIR),/tmp))/par_term_debug.log

# Base cargo run invocation — override LOG_LEVEL and DEBUG_LEVEL per target
# Usage: $(RUN_WITH_LOG) where callers set RUST_LOG / DEBUG_LEVEL before calling
RUN_BASE := cargo run

# Default target
.DEFAULT_GOAL := help

# Help target - display available commands
help:
	@echo "par-term - Cross-platform Terminal Emulator"
	@echo ""
	@echo "Available targets:"
	@echo "  make build        - Build the project (fast-release: optimized, no LTO)"
	@echo "  make build-full   - Build with full release optimizations (LTO, slow)"
	@echo "  make build-debug  - Build the project in debug mode"
	@echo "  make run          - Run the application (fast-release mode)"
	@echo "  make run-debug    - Run with debug logging"
	@echo ""
	@echo "Run with logging:"
	@echo "  make run-error   - Run with error level logs"
	@echo "  make run-warn    - Run with warning level logs"
	@echo "  make run-info    - Run with info level logs"
	@echo "  make run-perf    - Run with performance logging to /tmp/par-term-perf.log"
	@echo "  make run-debug   - Run with DEBUG_LEVEL=3 (logs to $(DEBUG_LOG))"
	@echo "  make run-trace   - Run with DEBUG_LEVEL=4 (most verbose)"
	@echo ""
	@echo "Text Shaping Testing:"
	@echo "  make test-fonts        - Run comprehensive text shaping test suite"
	@echo "  make benchmark-shaping - Run the PTY write stress test"
	@echo "  make test-text-shaping - Run both font tests and benchmark"
	@echo "  make bench-frame-path  - Time viewport cell extraction headlessly (needs a quiet host)"
	@echo ""
	@echo "Graphics Testing:"
	@echo "  make test-graphics     - Test graphics with debug logging"
	@echo "  make test-animations   - Test Kitty animations"
	@echo "  make tail-log          - Monitor debug log in real-time"
	@echo "  make watch-graphics    - Monitor graphics-related logs only"
	@echo "  make show-graphics-logs - Show recent graphics logs"
	@echo "  make clean-logs        - Clean debug logs"
	@echo ""
	@echo "Testing & Quality:"
	@echo "  make test        - Run all tests"
	@echo "  make check       - Check code without building"
	@echo "  make typecheck   - Type-check entire workspace (cargo check --workspace)"
	@echo "  make fmt         - Format code using rustfmt"
	@echo "  make lint        - Run clippy linter"
	@echo "  make checkall    - Format, lint, typecheck, and test"
	@echo "  make secret-scan - Scan for secrets (gitleaks, detect-private-key)"
	@echo "  make all         - Format, lint, test, and build"
	@echo ""
	@echo "macOS Bundle:"
	@echo "  make bundle         - Create macOS .app bundle (release mode)"
	@echo "  make bundle-install - Install .app bundle, binary, and ACP bridge"
	@echo "  make run-bundle     - Run as macOS .app (shows dock icon)"
	@echo ""
	@echo "Grind Loop (unattended /work-loop via ~/Repos/par-grind):"
	@echo "  make grind-start        - Start the grind loop (foreground; z.ai backend, effort high)"
	@echo "  make grind-stop         - Stop a running loop after the current iteration"
	@echo "  make grind-clean-logs   - Delete all but the newest 2 grind run dirs"
	@echo "                            (backends: grind-start-anthropic/zai/grok/codex/omp)"
	@echo ""
	@echo "Other:"
	@echo "  make clean       - Clean build artifacts"
	@echo "  make install     - Install the binary"
	@echo "  make completions-install - Install par-mux shell completions (bash/zsh/fish)"
	@echo "  make install-acp - Install Claude ACP bridge (@agentclientprotocol/claude-agent-acp)"
	@echo "  make acp-harness - Run ACP harness (set ARGS='...')"
	@echo "  make acp-smoke   - Run Claude+Ollama ACP smoke test with transcript"
	@echo "  make doc         - Generate rustdoc documentation (no-deps)"
	@echo "  make doc-open    - Generate and open rustdoc in the browser"
	@echo "  make doc-check   - Validate Markdown links and anchors (requires lychee)"
	@echo "  make check-line-counts - Enforce the 800-line production file limit"
	@echo "  make check-window-state-budget - Enforce the frozen WindowState hub budget (ARC-001)"
	@echo "  make check-terminology - Enforce the UX.md T1-T8 vocabulary in UI text and docs"
	@echo "  make docs-settings     - Regenerate SETTINGS.md and the CONFIG_REFERENCE.md Settings column"
	@echo "  make check-nomux       - Type-check the workspace without default features (no par-mux)"
	@echo "  make coverage    - Generate test coverage report"
	@echo "  make deploy      - Push the release tag to trigger Release and Deploy (tag-gated publishing)"
	@echo ""

# Build in dev-release mode (optimized, no full LTO — ~30-40s)
build:
	@echo "Building par-term (dev-release: optimized, thin LTO)..."
	cargo build --profile dev-release

# Build in full release mode (LTO + codegen-units=1 — ~3min, for distribution)
build-full:
	@echo "Building par-term (full release: LTO, single codegen unit)..."
	cargo build --release

# Build in debug mode
build-debug:
	@echo "Building par-term (debug mode)..."
	cargo build

# Alias for full release build (for distribution)
release: build-full
	@echo "Release binary: target/release/par-term"

# Run the application (dev-release for fast optimized builds)
run:
	@echo "Running par-term (dev-release mode)..."
	cargo run --profile dev-release

# Run the application in full release mode
run-release:
	@echo "Running par-term (full release mode)..."
	cargo run --release

# Run with error level logging
run-error:
	@echo "Running par-term (error level logs)..."
	RUST_LOG=error $(RUN_BASE)

# Run with warning level logging
run-warn:
	@echo "Running par-term (warn level logs)..."
	RUST_LOG=warn $(RUN_BASE)

# Run with info level logging (default)
run-info:
	@echo "Running par-term (info level logs)..."
	RUST_LOG=info $(RUN_BASE)

# Run with performance logging to file
run-perf:
	@echo "Running par-term with performance logging..."
	@echo "Logs will be written to: /tmp/par-term-perf.log"
	@echo ""
	@echo "💡 In another terminal, run:"
	@echo "   tail -f /tmp/par-term-perf.log | grep PERF"
	@echo ""
	RUST_LOG=info cargo run --release 2>&1 | tee /tmp/par-term-perf.log

# Run with debug level logging (uses custom DEBUG_LEVEL for file logging)
run-debug:
	@echo "Running par-term with DEBUG_LEVEL=3..."
	@echo "Debug log: $(DEBUG_LOG)"
	@echo ""
	@echo "In another terminal, run: make tail-log"
	@echo ""
	RUST_LOG=debug DEBUG_LEVEL=3 $(RUN_BASE) -- --log-level debug 2>&1 | tee $(DEBUG_LOG)

# Run with trace level logging (most verbose, uses custom DEBUG_LEVEL)
run-trace:
	@echo "Running par-term with DEBUG_LEVEL=4 (trace)..."
	@echo "Debug log: $(DEBUG_LOG)"
	@echo ""
	@echo "In another terminal, run: make tail-log"
	@echo ""
	RUST_LOG=trace DEBUG_LEVEL=4 $(RUN_BASE) -- --log-level trace 2>&1 | tee $(DEBUG_LOG)

# Run release build with debug logging
run-release-debug: release
	@echo "Running release build with DEBUG_LEVEL=3..."
	@echo "Debug log: $(DEBUG_LOG)"
	@echo ""
	@echo "In another terminal, run: make tail-log"
	@echo ""
	RUST_LOG=debug DEBUG_LEVEL=3 ./target/release/par-term 2>&1 | tee $(DEBUG_LOG)

# Run all tests (workspace-wide)
test:
	@echo "Running tests..."
	cargo test --workspace

# Run tests with output
test-verbose:
	@echo "Running tests (verbose)..."
	cargo test -- --nocapture

# Run specific test
test-one:
	@echo "Running specific test..."
	@echo "Usage: make test-one TEST=test_name"
	cargo test $(TEST)

# Check code without building
check:
	@echo "Checking code..."
	cargo check

# DEPRECATED alias for `checkall`. It used to run
# `cargo check --all-targets`, which the clippy `--all-targets` passes in
# `lint` already cover. Entry points: `check` (fast type-check), `checkall`
# (local gate), `checkall-ci` (CI-parity gate).
check-all: checkall
	@echo "note: 'make check-all' is deprecated; use 'make checkall'."

# Type-check the entire workspace (alias for cargo check --workspace)
typecheck:
	@echo "Type-checking workspace..."
	cargo check --workspace

# Format code
fmt:
	@echo "Formatting code..."
	cargo fmt

# Check formatting without modifying files
fmt-check:
	@echo "Checking code formatting..."
	cargo fmt -- --check

# Run clippy linter. Two passes: the whole workspace's tests/bins at default
# features (which include `mux`), then the whole workspace with every
# feature — the second covers the gated mux wiring and layout conformance
# in every member crate against the published core >= 0.50 (cards
# 01a0c723f7b070239ecc5f6fce02f4fc and 01a0c74bfdaf78f0b5b4463033ab5291).
lint:
	@echo "Running clippy..."
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy --workspace --all-targets --all-features -- -D warnings

# Currently identical to lint: the workspace-wide --all-features pass
# (deferred until the core >=0.50 pin raise, card 01a0c723) is part of lint.
lint-all: lint
	@echo "Clippy all targets passed."

# Run all quality checks (format-check, lint, typecheck, test) — does NOT mutate files
checkall: fmt-check lint typecheck test
	@echo "All quality checks passed!"

# Run CMD (default: cargo check --workspace) against the local core checkout.
# Manifests auto-revert on exit; never commit the patched state.
with-local-core:
	@echo "Running against vendored local core (manifests auto-revert on exit)..."
	scripts/with-local-core.sh $(CMD)

# Clean build artifacts and project-root log files
clean:
	@echo "Cleaning build artifacts..."
	cargo clean
	@echo "Removing project-root log files..."
	@rm -f *.log

# Install the binary (reuses release build); on macOS also installs the
# app bundle to /Applications and the ACP bridge
install: release
ifeq ($(shell uname),Darwin)
install: bundle install-acp
endif
	@echo "Installing par-term to ~/.cargo/bin/..."
	@cp target/release/par-term "$${HOME}/.cargo/bin/par-term"
	@scripts/sign-installed-artifact.sh par_term "$${HOME}/.cargo/bin/par-term"
	@scripts/build-par-mux.sh target/release/par-mux
	@scripts/install-par-mux-guarded.sh target/release/par-mux "$${HOME}/.cargo/bin/par-mux"
	@echo "Installed to ~/.cargo/bin/par-term (and par-mux daemon, version-guarded)"
ifeq ($(shell uname),Darwin)
	@echo "Installing par-term.app to /Applications..."
	@if [ -d "/Applications/par-term.app" ]; then \
		echo "Removing existing /Applications/par-term.app..."; \
		rm -rf /Applications/par-term.app; \
	fi
	@cp -R target/release/bundle/par-term.app /Applications/
	@echo "✅ Installed to /Applications/par-term.app"
endif

# Install shell integration scripts to ~/.config/par-term/
install-shell-integration:
	@echo "Installing shell integration scripts to ~/.config/par-term/..."
	@mkdir -p "$${HOME}/.config/par-term"
	@cp par-term-integrations/shell_integration/par_term_shell_integration.bash "$${HOME}/.config/par-term/shell_integration.bash"
	@cp par-term-integrations/shell_integration/par_term_shell_integration.zsh "$${HOME}/.config/par-term/shell_integration.zsh"
	@cp par-term-integrations/shell_integration/par_term_shell_integration.fish "$${HOME}/.config/par-term/shell_integration.fish"
	@echo "✅ Shell integration installed. Re-source your shell or open a new tab to activate."

# Install par-mux shell completions (bash/zsh/fish) generated by the par-mux
# binary itself. If par-mux is missing from PATH or predates the `completion`
# subcommand, print the manual per-shell one-liners instead of failing.
completions-install:
	@if ! command -v par-mux >/dev/null 2>&1 || ! par-mux completion bash >/dev/null 2>&1; then \
		echo "❌ no par-mux with 'completion' support on PATH (make install provides one). Manual per-shell one-liners:"; \
		echo '  par-mux completion bash > "$${BASH_COMPLETION_USER_DIR:-$$HOME/.local/share/bash-completion}/completions/par-mux"'; \
		echo '  par-mux completion zsh  > "$$HOME/.zfunc/_par-mux"'; \
		echo '  par-mux completion fish > "$$HOME/.config/fish/completions/par-mux.fish"'; \
		exit 0; \
	fi; \
	bash_dir="$${BASH_COMPLETION_USER_DIR:-$$HOME/.local/share/bash-completion}/completions"; \
	zsh_dir="$$HOME/.zfunc"; \
	fish_dir="$$HOME/.config/fish/completions"; \
	mkdir -p "$$bash_dir" "$$zsh_dir" "$$fish_dir"; \
	par-mux completion bash > "$$bash_dir/par-mux"; \
	par-mux completion zsh  > "$$zsh_dir/_par-mux"; \
	par-mux completion fish > "$$fish_dir/par-mux.fish"; \
	echo "✅ par-mux shell completions installed:"; \
	echo "  bash: $$bash_dir/par-mux"; \
	echo "  zsh:  $$zsh_dir/_par-mux (add $$zsh_dir to your fpath if it is not already, then restart the shell)"; \
	echo "  fish: $$fish_dir/par-mux.fish"

# Install ACP bridge used by Claude custom agents
install-acp:
	@command -v npm >/dev/null 2>&1 || { echo "❌ npm is required to install ACP bridge."; exit 1; }
	@if npm list -g --depth=0 @agentclientprotocol/claude-agent-acp >/dev/null 2>&1; then \
		echo "✅ ACP bridge already installed: $$(command -v claude-agent-acp || echo 'not found in PATH')"; \
	elif npm list -g --depth=0 @zed-industries/claude-agent-acp >/dev/null 2>&1; then \
		echo "Migrating deprecated @zed-industries/claude-agent-acp package..."; \
		npm uninstall -g @zed-industries/claude-agent-acp && \
		npm install -g @agentclientprotocol/claude-agent-acp; \
	elif command -v claude-agent-acp >/dev/null 2>&1; then \
		echo "❌ claude-agent-acp already exists but is not owned by an ACP npm package: $$(command -v claude-agent-acp)"; \
		echo "Remove or relocate that binary, then rerun make bundle-install."; \
		exit 1; \
	else \
		npm install -g @agentclientprotocol/claude-agent-acp; \
		echo "✅ ACP bridge installed: $$(command -v claude-agent-acp || echo 'not found in PATH')"; \
	fi

# Run the ACP harness (pass additional args via ARGS)
acp-harness:
	@echo "Running ACP harness..."
	cargo run --bin par-term-acp-harness -- $(ARGS)

# Reproducible Claude+Ollama smoke test for Assistant Panel ACP debugging
acp-smoke:
	@echo "Running ACP smoke test (agent=$(ACP_AGENT))..."
	@echo "Transcript: $(ACP_TRANSCRIPT)"
	cargo run --bin par-term-acp-harness -- \
		--agent "$(ACP_AGENT)" \
		--timeout-seconds $(ACP_TIMEOUT) \
		--idle-timeout-seconds $(ACP_IDLE_TIMEOUT) \
		--transcript-file "$(ACP_TRANSCRIPT)" \
		--prompt "$(ACP_SMOKE_PROMPT)"

# Generate documentation
doc:
	@echo "Generating documentation..."
	cargo doc --no-deps

# Generate and open documentation
doc-open:
	@echo "Generating and opening documentation..."
	cargo doc --no-deps --open

# Validate documentation links. Flags live in lychee.toml so this and the CI
# `docs` job cannot drift apart.
doc-check:
	@command -v lychee >/dev/null 2>&1 || { \
		echo "lychee not found. Install it with: cargo install lychee --locked"; \
		exit 1; \
	}
	@echo "Checking documentation links..."
	lychee './**/*.md'

# Enforce the file-size policy from CLAUDE.md: warn over 500 production lines,
# fail over 800. Counts production lines only -- `#[cfg(test)]` items are
# subtracted wherever they appear -- so test-heavy files are not false
# positives. Exemptions with reasons live in .line-count-exempt.
check-line-counts:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_line_counts.py"; \
		exit 1; \
	}
	@echo "Checking production file line counts..."
	python3 scripts/check_line_counts.py

# Freeze the WindowState hub (2026-10-30 audit). Fails when inherent
# `impl WindowState` blocks under src/ or fields on the struct exceed the
# ceilings frozen in scripts/check_window_state_budget.py. New behavior lands
# as a sub-struct in src/app/window_state/; the ceilings only move down.
check-window-state-budget:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_window_state_budget.py"; \
		exit 1; \
	}
	@echo "Checking the WindowState hub budget..."
	python3 scripts/check_window_state_budget.py

# Regenerate docs/features/SETTINGS.md and the Settings column of
# docs/CONFIG_REFERENCE.md from the Settings layout and search registry. The
# docs_tests tests fail (in make test) when either file drifts. macOS only:
# some controls draw on macOS only.
docs-settings:
	UPDATE_SETTINGS_DOCS=1 cargo test -p par-term-settings-ui --lib docs_tests

# UX.md T1-T8: "session" means only a par-mux/tmux session in user-facing
# text, and par-mux paths never say "tmux".
check-terminology:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_terminology.py"; \
		exit 1; \
	}
	@echo "Checking user-facing terminology..."
	python3 scripts/check_terminology.py

# Type-check the workspace with default features off (no `mux`). Every other
# gate builds default features only, so a mux-gated symbol referenced from
# ungated code compiles everywhere except here (cards 01a0dc0c29c7,
# 01a0ef3aa7ed).
check-nomux:
	@echo "Type-checking workspace without default features..."
	cargo check --workspace --no-default-features

# The installer selects a release manifest with REF and downloads content by
# immutable SOURCE_COMMIT. Both pins must move together with each release.
check-installer-ref:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_installer_ref.py"; \
		exit 1; \
	}
	@echo "Checking the installer release pin..."
	python3 scripts/check_installer_ref.py
	python3 -I scripts/test_shell_integration_installer.py

bump-installer-ref:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/bump_installer_ref.py"; \
		exit 1; \
	}
	@test -n "$(REF)" || { \
		echo "usage: make bump-installer-ref REF=vX.Y.Z"; \
		exit 1; \
	}
	python3 scripts/bump_installer_ref.py --ref "$(REF)"

# Run all checks (format, lint, test)
all: fmt lint test build
	@echo "All checks passed!"

# Secret scanning (gitleaks + detect-private-key), configured in
# .pre-commit-config.yaml. That config holds scanning hooks only, so this never
# rewrites a file. Note the gitleaks hook inspects the *staged* diff, so it is a
# no-op here when nothing is staged — the enforcing copy is the git hook that
# `pre-commit install` puts in place, which runs with the diff staged.
secret-scan:
	@command -v pre-commit >/dev/null 2>&1 || { \
		echo "pre-commit not found. Install it with: pipx install pre-commit"; \
		echo "Then enable the commit-time gate with: pre-commit install"; \
		exit 1; \
	}
	pre-commit run --all-files

# Pre-commit checks. secret-scan runs first: it is the cheapest gate and the
# one whose failure must not be buried under a full test run.
pre-commit: secret-scan fmt-check lint test
	@echo "Pre-commit checks passed!"

# CI checks (what CI would run)
ci: fmt-check lint-all check-nomux test check-line-counts check-window-state-budget check-terminology check-installer-ref
	@echo "CI checks passed!"

# CI-parity gate: `ci` plus cargo-deny (push-CI's license/vulnerability/ban
# check). The gate to pass before a push-safe claim; `checkall` stays fast.
checkall-ci: ci deny
	@echo "CI-parity checks passed!"

# Update dependencies
update:
	@echo "Updating dependencies..."
	cargo update

# Generate test coverage (requires tarpaulin)
coverage:
	@echo "Generating test coverage..."
	@command -v cargo-tarpaulin >/dev/null 2>&1 || { echo "cargo-tarpaulin not installed. Install with: cargo install cargo-tarpaulin"; exit 1; }
	cargo tarpaulin --out Html --output-dir coverage

# Benchmark (when benchmarks are added)
bench:
	@echo "Running benchmarks..."
	cargo bench

# Watch for changes and rebuild
watch:
	@echo "Watching for changes..."
	@command -v cargo-watch >/dev/null 2>&1 || { echo "cargo-watch not installed. Install with: cargo install cargo-watch"; exit 1; }
	cargo watch -x check -x test

# Watch and run
watch-run:
	@echo "Watching and running..."
	@command -v cargo-watch >/dev/null 2>&1 || { echo "cargo-watch not installed. Install with: cargo install cargo-watch"; exit 1; }
	cargo watch -x run

# Audit dependencies for security vulnerabilities
audit:
	@echo "Auditing dependencies..."
	@command -v cargo-audit >/dev/null 2>&1 || { echo "cargo-audit not installed. Install with: cargo install cargo-audit"; exit 1; }
	cargo audit

# Run cargo-deny for license/vulnerability/ban checking (deny.toml)
deny:
	@echo "Running cargo-deny checks..."
	@command -v cargo-deny >/dev/null 2>&1 || { echo "cargo-deny not installed. Install with: cargo install cargo-deny"; exit 1; }
	cargo deny check

# Show package info
info:
	@echo "Package information:"
	@cargo metadata --no-deps --format-version 1 | grep -E '"name"|"version"|"authors"|"description"'

# Create release build and package
package: release
	@echo "Creating release package..."
	@mkdir -p dist
	@cp target/release/par-term dist/
	@cp README.md LICENSE dist/
	@echo "Package created in dist/"

# macOS app bundle
bundle: release
ifeq ($(shell uname),Darwin)
	@echo "Creating macOS app bundle..."
	$(eval VERSION := $(shell grep '^version' Cargo.toml | head -1 | sed 's/.*"\(.*\)"/\1/'))
	@mkdir -p target/release/bundle/par-term.app/Contents/MacOS
	@mkdir -p target/release/bundle/par-term.app/Contents/Resources
	@cp target/release/par-term target/release/bundle/par-term.app/Contents/MacOS/
	@scripts/build-par-mux.sh target/release/bundle/par-term.app/Contents/MacOS/par-mux
	@cp assets/par-term.icns target/release/bundle/par-term.app/Contents/Resources/
	@sed 's/{{VERSION}}/$(VERSION)/g' assets/Info.plist.template > target/release/bundle/par-term.app/Contents/Info.plist
	@if security find-identity -v -p codesigning 2>/dev/null | grep -q '"Developer ID Application:'; then \
		ID=$$(security find-identity -v -p codesigning 2>/dev/null | grep '"Developer ID Application:' | head -1 | sed -E 's/.*"(.*)".*/\1/'); \
		echo "Signing bundle with: $$ID"; \
		codesign --force --timestamp --options runtime --sign "$$ID" target/release/bundle/par-term.app/Contents/MacOS/par-mux && \
		codesign --force --timestamp --options runtime --sign "$$ID" target/release/bundle/par-term.app/Contents/MacOS/par-term && \
		codesign --force --timestamp --options runtime --sign "$$ID" target/release/bundle/par-term.app; \
	else \
		echo "No Developer ID identity in keychain; leaving bundle ad-hoc signed"; \
	fi
	@echo "Bundle created at: target/release/bundle/par-term.app (version $(VERSION))"
else
	@echo "App bundle creation is only supported on macOS"
endif

# Run macOS app bundle (shows proper dock icon)
run-bundle: bundle
ifeq ($(shell uname),Darwin)
	@echo "Running par-term.app..."
	@open target/release/bundle/par-term.app
else
	@echo "App bundle is only supported on macOS"
	@echo "Running regular binary instead..."
	cargo run --release
endif

# Backwards-compatible alias: on macOS `make install` now installs the app
# bundle to /Applications, the binary to PATH, and the ACP bridge
bundle-install: install

# Build and install the macOS bundle against the local core checkout
bundle-install-local-core:
	scripts/with-local-core.sh sh -c 'cargo build --manifest-path /Users/probello/Repos/par-term-emu-core-rust/Cargo.toml --no-default-features --features mux-bin,attach --bin par-mux --release && $(MAKE) build-full && cp /Users/probello/Repos/par-term-emu-core-rust/target/release/par-mux target/release/par-mux'
	@$(MAKE) bundle
	@cp /Users/probello/Repos/par-term-emu-core-rust/target/release/par-mux target/release/bundle/par-term.app/Contents/MacOS/par-mux
	@cp target/release/par-term "$${HOME}/.cargo/bin/par-term"
	@cp /Users/probello/Repos/par-term-emu-core-rust/target/release/par-mux "$${HOME}/.cargo/bin/par-mux"
	@cp -R target/release/bundle/par-term.app /Applications/

# Generate config file example
config-example:
	@echo "# par-term configuration example" > config.yaml.example
	@echo "cols: 80" >> config.yaml.example
	@echo "rows: 24" >> config.yaml.example
	@echo "font_size: 14.0" >> config.yaml.example
	@echo "font_family: \"JetBrains Mono\"" >> config.yaml.example
	@echo "scrollback_size: 10000" >> config.yaml.example
	@echo "window_title: \"par-term\"" >> config.yaml.example
	@echo "theme: \"dark-background\"" >> config.yaml.example
	@echo "auto_copy_selection: false" >> config.yaml.example
	@echo "middle_click_paste: true" >> config.yaml.example
	@echo "screenshot_format: \"png\"" >> config.yaml.example
	@echo "Example config written to config.yaml.example"

# === Text Shaping Testing Targets ===

# Run comprehensive text shaping test suite
test-fonts:
	@echo "🔤 Running comprehensive font and text shaping tests..."
	@echo ""
	@echo "This test suite covers:"
	@echo "  ✓ Emoji with skin tones"
	@echo "  ✓ Flag emoji (Regional Indicators)"
	@echo "  ✓ ZWJ sequences"
	@echo "  ✓ Complex scripts (Arabic, Devanagari, Thai)"
	@echo "  ✓ BiDi text (LTR + RTL)"
	@echo "  ✓ Combining diacritics"
	@echo "  ✓ Programming ligatures"
	@echo "  ✓ Wide character rendering"
	@echo ""
	@./scripts/test_fonts.sh

# Run the PTY write stress test (historical target name).
benchmark-shaping:
	@./scripts/benchmark_text_shaping.sh

# Run both font tests and benchmark
test-text-shaping: test-fonts benchmark-shaping
	@echo ""
	@echo "✅ Text shaping tests and benchmarks complete!"

# Headless timing of viewport cell extraction at 200x50 and 400x120. A timing,
# not a pass/fail check: run it on a quiet host. Prints one JSON line per
# grid size. Pane instance build time and gather lock misses are reported in
# the PERF log line of a running app (Build= and LockMiss=).
#
# The pass/fail part of the frame-path gate is a unit test, not a timing:
# pane_render::tests::slot_budget_* in par-term-render pins the instance
# budget a pane reserves per cell at 200x50 and 400x120, so a change that
# makes a cell cost more instances fails `make test`.
bench-frame-path:
	cargo test --profile dev-release -p par-term-terminal --test extraction_bench -- --ignored --nocapture

# === Graphics Testing Targets ===

# Monitor the debug log
tail-log:
	@if [ ! -f $(DEBUG_LOG) ]; then \
		echo "Debug log not found."; \
		echo ""; \
		echo "Start par-term with: make run-debug"; \
		exit 1; \
	fi
	@echo "Monitoring $(DEBUG_LOG)..."
	@echo "Press Ctrl+C to stop"
	@echo ""
	tail -f $(DEBUG_LOG)

# Watch log with graphics filtering
watch-graphics:
	@if [ ! -f $(DEBUG_LOG) ]; then \
		echo "Debug log not found."; \
		echo ""; \
		echo "Start par-term with: make run-debug"; \
		exit 1; \
	fi
	@echo "Monitoring $(DEBUG_LOG) (graphics only)..."
	@echo "Press Ctrl+C to stop"
	@echo ""
	tail -f $(DEBUG_LOG) | grep -i --line-buffered "graphics\|terminal\|animation\|sixel\|kitty"

# Test graphics with debug logging
test-graphics:
	@echo "Graphics Testing Mode"
	@echo ""
	@echo "Starting par-term with DEBUG_LEVEL=4..."
	@echo ""
	@echo "Debug log: $(DEBUG_LOG)"
	@echo ""
	@echo "In another terminal, run:"
	@echo "   make tail-log         (all logs)"
	@echo "   make watch-graphics   (graphics only)"
	@echo ""
	@echo "In par-term, run test:"
	@echo "   bash scripts/test_sixel.sh"
	@echo ""
	DEBUG_LEVEL=4 $(RUN_BASE)

# Clean debug logs
clean-logs:
	@echo "Cleaning debug logs..."
	@rm -f $(DEBUG_LOG)
	@echo "Debug logs cleaned"

# Show recent graphics-related logs
show-graphics-logs:
	@if [ ! -f $(DEBUG_LOG) ]; then \
		echo "Debug log not found."; \
		echo ""; \
		echo "Start par-term with: make run-debug"; \
		exit 1; \
	fi
	@echo "Recent graphics-related logs:"
	@echo ""
	@grep -i "graphics\|terminal\|animation\|sixel" $(DEBUG_LOG) | tail -30

# Test animations specifically
test-animations:
	@echo "Animation Testing Mode"
	@echo ""
	@echo "Starting par-term with DEBUG_LEVEL=4..."
	@echo ""
	@echo "Debug log: $(DEBUG_LOG)"
	@echo ""
	@echo "In another terminal, run: make watch-graphics"
	@echo ""
	@echo "In par-term, run:"
	@echo "   uv run python ../par-term-emu-core-rust/scripts/test_kitty_animation.py"
	@echo ""
	DEBUG_LEVEL=4 $(RUN_BASE)

# === Profiling Targets ===

# Profile with flamegraph (CPU profiling)
profile:
	@echo "🔥 Profiling with flamegraph..."
	@command -v cargo-flamegraph >/dev/null 2>&1 || { echo "❌ cargo-flamegraph not installed."; echo "Install with: cargo install flamegraph"; exit 1; }
	@echo ""
	@echo "This will:"
	@echo "  1. Build in release mode with debug symbols"
	@echo "  2. Run par-term and collect CPU samples"
	@echo "  3. Generate flamegraph.svg when you quit"
	@echo ""
	@echo "💡 Use the terminal normally, then quit to generate the flamegraph"
	@echo ""
	cargo flamegraph --release --output flamegraph.svg

# Profile with perf (Linux only)
profile-perf:
	@echo "📊 Profiling with perf..."
	@command -v perf >/dev/null 2>&1 || { echo "❌ perf not installed (Linux only)"; exit 1; }
	@echo "Recording 30 seconds of perf data..."
	@echo "Use the terminal normally during this time"
	cargo build --release
	perf record -F 99 -g --call-graph=dwarf -- target/release/par-term
	@echo ""
	@echo "Generating report..."
	perf report

# Profile with Instruments (macOS only)
profile-instruments:
	@echo "🎯 Profiling with Instruments (macOS)..."
	@command -v instruments >/dev/null 2>&1 || { echo "❌ Instruments not found (macOS only)"; exit 1; }
	cargo build --release
	@echo "Starting Instruments Time Profiler..."
	@echo "Use the terminal normally, then stop recording in Instruments"
	instruments -t "Time Profiler" target/release/par-term

# === Deployment Targets ===

# Trigger the release. Publishing is tag-gated (see .github/workflows/release.yml):
# only a v* tag push runs the publish jobs; `gh workflow run` builds and tests
# without publishing. Refuses a dirty tree (the workflow reads Cargo.toml from
# the tagged commit) and an already-released version.
deploy:
	@echo "🚀 Release gate: publishing is tag-gated — pushing the release tag..."
	@test -z "$$(git status --porcelain)" || { echo "❌ Uncommitted changes — commit before releasing."; git status --short; exit 1; }
	@VERSION=$$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1); \
	TAG="v$$VERSION"; \
	if git ls-remote --tags origin "refs/tags/$$TAG" | grep -q .; then \
	  echo "❌ Tag $$TAG is already on origin — v$$VERSION appears already released."; \
	  echo "   Bump the version in Cargo.toml first, then re-run make deploy."; \
	  exit 1; \
	fi; \
	if git rev-parse -q --verify "refs/tags/$$TAG" >/dev/null 2>&1; then \
	  echo "✓ Tag $$TAG exists locally, pushing it"; \
	else \
	  git tag -a "$$TAG" -m "Release $$TAG"; \
	  echo "✓ Created $$TAG at HEAD"; \
	fi; \
	git push origin "$$TAG"; \
	echo "✅ $$TAG pushed — Release and Deploy is publishing v$$VERSION."; \
	echo "   Progress: https://github.com/paulrobello/par-term/actions"

# ==== Grind loop (~/Repos/par-grind) ========================================
# The full grind target set, pasted from par-grind's examples/Makefile.grind.
# Targets are project-agnostic — per-project knobs (prompt, model, clean
# command, post-iter check) live in the project's .grind.local.json; every
# GRIND_* env var overrides a config key. See the par-grind README's config
# table. Pasted rather than included so `make help` output stays clean
# (include + a grep-based help target renders file-prefixed lines).
#
# Invoked via `bash` on purpose: `ps` then shows `bash …/grind.sh <repo>`,
# the command shape grind's overseer recipes and probes match on. A
# shebang-direct invocation puts the script at a different ps field and reads
# as grind GONE to them.
GRIND_SH := $(HOME)/Repos/par-grind/grind.sh

# grind-start runs the z.ai backend at effort high (2026-09-12);
# grind-start-zai keeps the zai arm's default effort (xhigh).
grind-start: ## Run the grind loop against this repo (foreground; z.ai backend, effort high)
	GRIND_BACKEND=zai GRIND_EFFORT=high bash $(GRIND_SH) "$(CURDIR)"

grind-start-anthropic: ## Run the grind loop against the Anthropic backend (foreground; model opus[1m], effort high)
	GRIND_BACKEND=anthropic GRIND_MODEL=opus[1m] GRIND_EFFORT=high bash $(GRIND_SH) "$(CURDIR)"

grind-start-zai: ## Run the grind loop against the z.ai backend (foreground; needs ZAI_API_KEY)
	GRIND_BACKEND=zai bash $(GRIND_SH) "$(CURDIR)"

grind-start-grok: ## Run the grind loop against the Grok backend (foreground; needs grok CLI login)
	GRIND_BACKEND=grok bash $(GRIND_SH) "$(CURDIR)"

grind-start-codex: ## Run the grind loop against the Codex backend (foreground; needs codex CLI login)
	GRIND_BACKEND=codex bash $(GRIND_SH) "$(CURDIR)"

# The omp arm is the only one with NO default model: OMP v18 applies
# --provider during explicit model resolution, so grind.sh derives omp's
# --provider from the exact model id (glm-5.3/glm-5.3-flash -> zai,
# gpt-5.6-terra/gpt-5.6-luna -> openai-codex, grok-4.6 -> xai-oauth).
# Refuse to launch without one rather than guess a provider.
grind-start-omp: ## Run the grind loop against the OMP backend (foreground; GRIND_MODEL required — provider derived from the exact model id)
	@test -n "$(GRIND_MODEL)" || { echo "grind-start-omp: GRIND_MODEL is required, e.g. GRIND_MODEL=glm-5.3 — the omp arm derives omp's --provider from the exact model id (glm-5.3/glm-5.3-flash->zai, gpt-5.6-terra/gpt-5.6-luna->openai-codex, grok-4.6->xai-oauth)" >&2; exit 2; }
	GRIND_BACKEND=omp GRIND_MODEL="$(GRIND_MODEL)" bash $(GRIND_SH) "$(CURDIR)"

grind-stop: ## Ask a running grind loop to stop after the current iteration
	@touch .exit-grind
	@echo "wrote .exit-grind — the loop stops after the current iteration finishes"

# .exit-grind is checked only at the top of each iteration: a stop takes
# effect once the in-flight session ends, and grind removes the file itself
# on exit — a grind-stop with nothing running just clears a stale sentinel.
# grind-start runs in the FOREGROUND (it owns the terminal); grind-stop runs
# from a second shell.

# 2*/ matches only the date-named run dirs — the latest symlink, the run.jsonl
# ledger, and stdout logs live at the root and never match. The newest 2 by
# mtime are kept (the active run is always newest, and the latest symlink's
# own target is excluded from removal as a belt-and-braces guard).
grind-clean-logs: ## Delete all but the newest 2 grind run dirs (latest symlink, run.jsonl kept)
	@latest=$$(readlink .grind-logs/latest 2>/dev/null | xargs basename 2>/dev/null); \
	old=$$(ls -dt .grind-logs/2*/ 2>/dev/null | tail -n +3 | sed 's:/$$::'); \
	[ -n "$$old" ] || { echo "grind-clean-logs: nothing to remove (<= 2 run dirs)"; exit 0; }; \
	if [ -n "$$latest" ]; then old=$$(echo "$$old" | grep -v "/$$latest$$"); fi; \
	[ -n "$$old" ] || { echo "grind-clean-logs: nothing to remove"; exit 0; }; \
	echo "$$old" | sed 's/^/  removing /'; \
	echo "$$old" | xargs rm -rf; \
	echo "grind-clean-logs: $$(ls -d .grind-logs/2*/ 2>/dev/null | wc -l | tr -d ' ') run dir(s) remain"

# ---------------------------------------------------------------------------
# Version-ref publish gate (ARC-108, audit 2026-11-27): verifies every
# intra-workspace `version = "..."` ref in the sub-crate manifests matches
# the dependency's own version, walking the CLAUDE.md layer order. Run before
# publishing; see CLAUDE.md "Sub-Crate Dependency Graph".
# ---------------------------------------------------------------------------
check-version-refs:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_version_refs.py"; \
		exit 1; \
	}
	@python3 scripts/check_version_refs.py

# ---------------------------------------------------------------------------
# Published-crate gates: a sub-crate that inherits a dependency version from
# the root [workspace.dependencies] table (the core pin, egui, notify) gets a
# different published manifest although no file in its directory changes, and
# the release publishes only versions missing from crates.io. `git log` over
# the crate directories sees neither, so a kept version ships its stale
# crates.io copy (the published par-term 0.59.0 and 0.60.0 did not compile for
# a cargo install consumer). The same gate fails when the root does not pin a
# sibling exactly (=x.y.z) and when a crate whose requirement on a sibling
# workspace crate moved to an incompatible version is published at a version a
# caret on the old one still selects (external dependencies are out of scope).
# ---------------------------------------------------------------------------
check-published:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_published_crates.py"; \
		exit 1; \
	}
	@echo "Comparing the packaged crates with crates.io..."
	python3 -I scripts/test_check_published_crates.py
	python3 scripts/check_published_crates.py

# The graph a crates.io consumer gets mixes the crates this release publishes
# with the crates.io copies of every member that keeps its version; only that
# mixture shows two versions of a workspace crate or a requirement no
# published crate satisfies. CI and `cargo publish --dry-run` build the git
# checkout, where path dependencies always agree.
check-publish-graph:
	@command -v python3 >/dev/null 2>&1 || { \
		echo "python3 not found; it is required by scripts/check_publish_graph.py"; \
		exit 1; \
	}
	@echo "Type-checking the graph a crates.io consumer gets..."
	python3 scripts/check_publish_graph.py
