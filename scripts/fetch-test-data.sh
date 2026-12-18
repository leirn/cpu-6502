#!/usr/bin/env bash
# Download the conformance test data into test-data/ (not stored in this
# repository: the suites are large, and Klaus Dormann's tests are GPL-3.0).
#
#   test-data/klaus/6502_functional_test.bin   prebuilt by Klaus Dormann
#   test-data/klaus/6502_decimal_test.bin      assembled here, needs cc65 (ca65 + ld65)
#   test-data/sst/6502/*.json                  SingleStepTests, NMOS
#   test-data/sst/nes6502/*.json               SingleStepTests, Ricoh 2A03
#
# By default only a subset of SingleStepTests is fetched (see SST_OPCODES):
# one file per kind of bus sequence. Set SST_ALL=1 for the 256 opcodes
# (about 1.6 GB for both variants).
#
# Sources are pinned to fixed commits.
set -euo pipefail

KLAUS_COMMIT=7954e2dbb49c469ea286070bf46cdd71aeb29e4b
KLAUS_CA65_COMMIT=966b1a35049f9d8be44ad092ec6d43d5ba1831b3
SST_COMMIT=2f6980a2d95757486c7bee24355c360e40e2a224

# Interrupts and stack (00 BRK, 20 JSR, 40 RTI, 60 RTS), branches (10, f0),
# JMP (ind) page bug (6c), ADC/SBC with decimal mode (61, 69, 71, 7d, e9),
# read-modify-write (fe), unofficial RMW and decimal ARR (6b, 7f),
# indexed stores (91, 9d) and unstable stores (9b).
SST_OPCODES=(00 10 20 40 60 61 69 6b 6c 71 7d 7f 91 9b 9d e9 f0 fe)

cd "$(dirname "$0")/.."
DATA=test-data

download() {
    local url="$1" target="$2"
    if [ ! -s "$target" ]; then
        mkdir -p "$(dirname "$target")"
        curl -sSfL --retry 3 -o "$target.part" "$url"
        mv "$target.part" "$target"
    fi
}

# Klaus Dormann's functional test, prebuilt
download "https://raw.githubusercontent.com/Klaus2m5/6502_65C02_functional_tests/${KLAUS_COMMIT}/bin_files/6502_functional_test.bin" \
    "$DATA/klaus/6502_functional_test.bin"

# Klaus Dormann's decimal test: only distributed as source (ca65 port by amb5l)
CA65_URL="https://raw.githubusercontent.com/amb5l/6502_65C02_functional_tests/${KLAUS_CA65_COMMIT}/ca65"
download "$CA65_URL/6502_decimal_test.ca65" "$DATA/klaus/src/6502_decimal_test.ca65"
download "$CA65_URL/example.cfg" "$DATA/klaus/src/example.cfg"
if [ ! -s "$DATA/klaus/6502_decimal_test.bin" ]; then
    if command -v ca65 > /dev/null && command -v ld65 > /dev/null; then
        (
            cd "$DATA/klaus/src"
            ca65 -o 6502_decimal_test.o 6502_decimal_test.ca65
            ld65 6502_decimal_test.o -o ../6502_decimal_test.bin -C example.cfg
        )
    else
        echo "cc65 not found: 6502_decimal_test.bin not built (apt install cc65)" >&2
    fi
fi

# SingleStepTests
if [ "${SST_ALL:-0}" = 1 ]; then
    mapfile -t SST_OPCODES < <(for i in $(seq 0 255); do printf "%02x\n" "$i"; done)
fi
for variant in 6502 nes6502; do
    for opcode in "${SST_OPCODES[@]}"; do
        download "https://raw.githubusercontent.com/SingleStepTests/65x02/${SST_COMMIT}/${variant}/v1/${opcode}.json" \
            "$DATA/sst/${variant}/${opcode}.json"
    done
done

echo "Test data ready in $DATA/"
