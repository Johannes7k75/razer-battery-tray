CARGO ?= cargo

.PHONY: build test install

build:
	"$(CARGO)" build --locked --release --target-dir target

test:
	"$(CARGO)" test --locked

install:
	CARGO="$(CARGO)" ./install.sh
