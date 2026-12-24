# The game's art and fonts are its own: copied from the unpacked game, never committed.
ART = ../base/data_001/gfx/ui/skin
FONTS = ../base/data_014/gfx/fonts
SKIN = dialog_background_02 dialog_panel_01 list_item_01 list_item_01_hovered list_item_02 \
	list_item_02_hovered button_04_default button_04_hovered text_input_300x40_default \
	text_input_300x40_selected slider_button line_gold inventory_tent arrow_left arrow_right
JOBS = nice -n 10

run: skin catalog/catalog.json
	$(JOBS) cargo run -j 9

test:
	$(JOBS) cargo test -j 9

skin: Makefile
	mkdir -p skin/fonts
	cp $(SKIN:%=$(ART)/%.png) skin/
	cp $(FONTS)/cinzel/Cinzel-Bold.ttf $(FONTS)/free_universal/FreeUniversal-BoldItalic.ttf \
		$(FONTS)/free_universal/FreeUniversal-{Regular,Bold,Italic}-edited.ttf skin/fonts/
	touch skin

catalog/catalog.json:
	python3 ../service/prep/launcher_catalog.py catalog

catalog:
	python3 ../service/prep/launcher_catalog.py catalog

# dist/ is all a player needs; the toolchain is that of the gpui probe
win7: skin catalog/catalog.json
	. ~/vm/win7/env.sh && \
		export CARGO_TARGET_X86_64_WIN7_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" && \
		$(JOBS) cargo xwin build --release -j 9 -Z build-std=std,panic_abort \
		--target x86_64-win7-windows-msvc --target-dir ~/.cache/bbm-launcher/target-win7
	mkdir -p dist
	cp ~/.cache/bbm-launcher/target-win7/x86_64-win7-windows-msvc/release/bbm-launcher.exe dist/
	cp -r skin catalog dist/

SHELL = /bin/bash
.PHONY: run test catalog win7
