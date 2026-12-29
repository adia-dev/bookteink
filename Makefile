# make          the app, dist/manga-shelf/ ready for the card's plugins folder
# make test     logic tests, then the app itself on the desktop runner
# COVERS=<dir>  mangaproc's X4 output: its covers go into dist/ too
TARGET = riscv32im-unknown-none-elf
ELF = target/$(TARGET)/release/manga-shelf
OBJCOPY = $(shell rustc --print sysroot)/lib/rustlib/$(shell rustc -vV | sed -n 's/host: //p')/bin/rust-objcopy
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

$(RUNNER):
	$(MAKE) -C vendor/dessen RUST=no FREEINK_SDK=$(CURDIR)/vendor/freeink-sdk build/dessen

test: $(APP)/app.bin $(RUNNER)
	cargo test --lib
	python3 tests/screens.py

clean:
	rm -rf dist target

.PHONY: all covers test clean
