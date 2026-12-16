.DEFAULT_GOAL := help

CARGO ?= cargo

.PHONY: help build build-release check fmt fmt-check clippy doc test

help: ## List development commands
	@awk 'BEGIN { FS = ":.*## " } /^[a-zA-Z0-9_-]+:.*## / { printf "  %-14s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

build: ## Build the library
	$(CARGO) build --locked

build-release: ## Build the optimized library
	$(CARGO) build --locked --release

check: fmt-check clippy doc ## Check formatting, lints and API documentation without editing source

fmt: ## Format Rust files
	$(CARGO) fmt --all

fmt-check: ## Check Rust formatting
	$(CARGO) fmt --all -- --check

clippy: ## Lint all targets with minimal and full features
	$(CARGO) clippy --locked --no-default-features --all-targets -- -D warnings
	$(CARGO) clippy --locked --all-features --all-targets -- -D warnings

doc: ## Build the API docs and reject warnings
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --locked --no-deps --all-features

test: ## Run non-destructive unit, integration and doc tests
	$(CARGO) test --locked --no-default-features
	$(CARGO) test --locked --features image
ifeq ($(shell uname -s),Linux)
	$(CARGO) test --locked --features wayland
endif
	$(CARGO) test --locked --all-features
