# The game's art and fonts are its own: copied from the unpacked game, never committed.
UI = ../base/data_001/gfx/ui
ART = $(UI)/skin
FONTS = ../base/data_014/gfx/fonts
# The loose one the game reads: that in the archive has thin Russian letters
TITLES = $(HOME)/.local/share/Steam/steamapps/common/Battle\ Brothers/data/gfx/fonts/cinzel
SKIN = dialog_background_01 main_menu_logo barber_textbox text_input_300x40_default \
	text_input_300x40_selected slider_button arrow_left arrow_right
CACHE = $(HOME)/.cache/bbm-launcher
JOBS = nice -n 10
# The launcher tells when it was built
fast build win7: export BUILT := $(shell date "+%F %H:%M")
WIN7 = x86_64-win7-windows-msvc

# The programs lie here
run:
	./bbm-launcher

# Launchers take each build from the catalog themselves
fast: skin
	$(JOBS) cargo build --profile fast -j 8
	cp --remove-destination $(CACHE)/target/fast/bbm-launcher .
	python3 publish.py linux bbm-launcher

build: skin
	$(JOBS) cargo build --release -j 8

test: skin
	$(JOBS) cargo test -j 8
	python3 -m pytest -q -p no:cacheprovider tests catalog_build

skin: Makefile icon.py backs.py
	mkdir -p skin/fonts
	cp $(SKIN:%=$(ART)/%.png) skin/
	cp $(TITLES)/Cinzel-Bold.ttf $(FONTS)/free_universal/FreeUniversal-BoldItalic.ttf \
		$(FONTS)/free_universal/FreeUniversal-{Regular,Bold,Italic}-edited.ttf skin/fonts/
	python3 icon.py skin/main_menu_logo.png skin/icon
	python3 backs.py $(UI) skin
	touch skin

catalog/catalog.json:
	python3 catalog_build/build.py catalog

catalog:
	python3 catalog_build/build.py catalog

# For Windows 7 and newer
win7: skin
	. ~/vm/win7/env.sh && export CARGO_HOME=~/.cargo && \
		export CARGO_TARGET_X86_64_WIN7_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" && \
		$(JOBS) cargo xwin build --release -j 8 -Z build-std=std,panic_abort \
		--target $(WIN7) --target-dir $(CACHE)/target-win7
	cp $(CACHE)/target-win7/$(WIN7)/release/bbm-launcher.exe .
	python3 publish.py windows bbm-launcher.exe

SHELL = /bin/bash
.PHONY: run fast build test catalog win7
