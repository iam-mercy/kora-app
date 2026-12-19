default: build

all: test

test: build
	cargo test

build:
	stellar contract build
	@TARGET_DIR=$$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
	ls -l "$$TARGET_DIR/wasm32v1-none/release/"*.wasm

fmt:
	cargo fmt --all

clean:
	cargo clean --package pet-transfer-adoption
