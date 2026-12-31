# make          the app, dist/bookteink/ ready for the card's plugins folder
# make test     logic tests, then the app itself on the desktop runner
# make covers COVERS=<manga folder>   its covers go into dist/ too, for your own card
# make release  the zip to publish, without any covers
TARGET = riscv32im-unknown-none-elf
ELF = target/$(TARGET)/release/bookteink
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
# Rust's own copy cannot find its library on some Linux toolchains.
OBJCOPY = $(firstword $(shell command -v llvm-objcopy) $(wildcard $(shell rustc --print sysroot)/lib/rustlib/*/bin/rust-objcopy))
RUNNER = target/runner/build/dessen
APP = dist/bookteink

all: $(APP)/app.bin

$(APP)/app.bin: $(wildcard src/*.rs) plugin/manifest.json Cargo.toml .cargo/config.toml
	cargo build --release --bin bookteink --target $(TARGET)
	@mkdir -p $(APP)
	$(OBJCOPY) -O binary $(ELF) $@
	cp plugin/manifest.json $(APP)/

covers: $(APP)/app.bin
	python3 tools/pack_covers.py "$(COVERS)" $(APP)/covers

release: $(APP)/app.bin
	rm -rf dist/release && mkdir -p dist/release/bookteink
	cp $(APP)/app.bin $(APP)/manifest.json LICENSE THIRD_PARTY.md dist/release/bookteink/
	cd dist/release && zip -qrX bookteink-$(VERSION).zip bookteink

# dessen's desktop runner, with the 4 MB a reader gives an app instead of its own 1 MB.
$(RUNNER): vendor/dessen/host/Session.cpp
	rm -rf target/runner && mkdir -p target && cp -R vendor/dessen target/runner && rm -rf target/runner/build
	sed 's/mem_(1u << 20, 0)/mem_(4u << 20, 0)/' vendor/dessen/host/Session.cpp > target/runner/host/Session.cpp
	grep -q '4u << 20, 0' target/runner/host/Session.cpp
	$(MAKE) -C target/runner RUST=no FREEINK_SDK=$(CURDIR)/vendor/freeink-sdk build/dessen

test: $(APP)/app.bin $(RUNNER)
	cargo test --lib
	python3 tests/screens.py
	python3 tools/bench.py --check

clean:
	rm -rf dist target

.PHONY: all covers release test clean
