# eaux-static-format: a prototype formatter with a direct call per field.
CARGO ?= cargo

$(info Entering directory `$(shell pwd)') # '

.DEFAULT_GOAL := all

.PHONY: all
all: lint test

.PHONY: build
build:
	$(CARGO) build --all-targets

.PHONY: test
test:
	$(CARGO) test

.PHONY: lint
lint: fmt-check clippy

.PHONY: fmt
fmt:
	$(CARGO) fmt --all

.PHONY: fmt-check
fmt-check:
	$(CARGO) fmt --all --check

.PHONY: clippy
clippy:
	$(CARGO) clippy --all-targets -- -D warnings

.PHONY: doc
doc:
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --no-deps

.PHONY: bench
bench:
	$(CARGO) bench --bench format

# Every f32 against format!. About 90 seconds on 16 cores.
.PHONY: test-exhaustive
test-exhaustive:
	$(CARGO) test --release --test differential -- --ignored

# The crate is not published (publish = false), so there is nothing to package.
.PHONY: package
package:

.PHONY: clean
clean:
	$(CARGO) clean
