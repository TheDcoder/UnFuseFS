#!/bin/sh
# Source: https://github.com/johnthagen/min-sized-rust
RUSTFLAGS="-Zlocation-detail=none -Zunstable-options -Cpanic=immediate-abort" cargo +nightly build \
	-Z build-std=std,panic_abort \
	-Z build-std-features="optimize_for_size" \
	--release --target ${TARGET_PLATFORM:-host-tuple}
