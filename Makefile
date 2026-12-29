# make          the app, dist/manga-shelf/ ready for the card's plugins folder
# make test     logic tests, then the app itself on the desktop runner
# make covers COVERS=<manga folder>   its covers go into dist/ too, for your own card
# make release  the zip to publish, without any covers
TARGET = riscv32im-unknown-none-elf
ELF = target/$(TARGET)/release/manga-shelf
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
# Rust's own copy cannot find its library on some Linux toolchains.
OBJCOPY = $(firstword $(shell command -v llvm-objcopy) $(wildcard $(shell rustc --print sysroot)/lib/rustlib/*/bin/rust-objcopy))
RUNNER = vendor/dessen/build/dessen
APP = dist/manga-shelf

all: $(APP)/app.bin

$(APP)/app.bin: src/lib.rs src/main.rs plugin/manifest.json Cargo.toml .cargo/config.toml
	cargo build --release --bin manga-shelf --target $(TARGET)
	@mkdir -p $(APP)
	$(OBJCOPY) -O binary $(ELF) $@
	cp plugin/manifest.json $(APP)/

covers: $(APP)/app.bin
	python3 tools/pack_covers.py "$(COVERS)" $(APP)/covers

release: $(APP)/app.bin
	rm -rf dist/release && mkdir -p dist/release/manga-shelf
	cp $(APP)/app.bin $(APP)/manifest.json LICENSE THIRD_PARTY.md dist/release/manga-shelf/
	cd dist/release && zip -qrX manga-shelf-$(VERSION).zip manga-shelf

$(RUNNER):
	$(MAKE) -C vendor/dessen RUST=no FREEINK_SDK=$(CURDIR)/vendor/freeink-sdk build/dessen

test: $(APP)/app.bin $(RUNNER)
	cargo test --lib
	python3 tests/screens.py

clean:
	rm -rf dist target

.PHONY: all covers release test clean
