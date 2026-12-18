.DEFAULT_GOAL := help

CARGO ?= cargo
export CARGO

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
	bash scripts/ci.sh fmt

clippy: ## Lint all targets with minimal and full features
	bash scripts/ci.sh lint

doc: ## Build the API docs and reject warnings
	bash scripts/ci.sh doc

test: ## Run non-destructive unit, integration and doc tests
	bash scripts/ci.sh test
