# AGENTS.md — CLN Extractor

> Guidelines for AI coding agents working with this Rust tool.

## What This Tool Does

Extracts files from Uprising 2: Lead and Destroy `.CLN` archive files. These are proprietary archives containing game assets (textures, sprites, palettes, UI graphics).

## Quick Start

```bash
# Build
cargo build --release

# List contents of a CLN archive
./target/release/cln_extractor path/to/SHELL.CLN --list

# Extract all files
./target/release/cln_extractor path/to/SHELL.CLN -o output_directory

# Extract with filter (e.g., only mainmenu files)
./target/release/cln_extractor path/to/SHELL.CLN --filter mainmenu -v
```

## Archive Format Summary

| Field | Type | Description |
|-------|------|-------------|
| num_entries | u32 | Number of entries in archive |
| entries[] | Entry | Repeated num_entries times |

**Entry structure:**
- `u32` path_length
- `[u8; path_length]` path (Windows-style backslashes)
- `u32` packed_info: `(compression_method << 16) | size_hint`
- `u32` uncompressed_size (0 for raw files, 1 for directories)
- `u32` offset in archive

**Compression methods:**
- 0 = uncompressed (size_hint is file size)
- 1, 3, 4, 8 = RLE compressed (count, value pairs)
- method > 0 with uncompressed_size == 0 = raw file with method flag

**File data:** Prefixed with "MAGIC NUMBER" (12 bytes ASCII)

## Key Files

| File | Purpose |
|------|---------|
| `src/main.rs` | CLI and extraction logic |
| `Cargo.toml` | Dependencies (anyhow, clap) |
| `README.md` | User documentation |

## Known CLN Archives

| Archive | Size | Contents |
|---------|------|----------|
| `SHELL.CLN` | 5.4 MB | Menu assets, UI, sprites, palettes |
| `uprising.cln` | 63 MB | Main game data (untested but should work) |

## Extracted Asset Locations

From `SHELL.CLN`:
- `media/dibs/mainmenu/` — Main menu backgrounds and UI
- `media/dibs/intros/` — Intro/loading screens  
- `media/palettes/` — 8-bit color palettes (.bmp)
- `sprites/` — Animated sequences (.sqc format)
- `skys/` — Sky textures (.TGA)

## Future Work

- `.sqc` sprite format is undocumented — needs reverse engineering
- Could add progress bar for large archives
- Could support batch extraction of multiple CLN files
