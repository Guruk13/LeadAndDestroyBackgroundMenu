# CLN Extractor

A Rust tool to extract files from Uprising 2: Lead and Destroy `.CLN` archive files.

## Usage

```bash
# Build
cargo build --release

# List files in archive
./target/release/cln_extractor game.CLN --list

# Extract all files
./target/release/cln_extractor game.CLN -o output_dir

# Extract with filter
./target/release/cln_extractor game.CLN --filter mainmenu -v

# Verbose extraction
./target/release/cln_extractor game.CLN -o output_dir -v
```

## Archive Format

The CLN format is a simple archive with:

- **Header**: `u32` number of entries
- **Entries**: For each file/directory:
  - `u32` path length
  - Path string (Windows backslashes)
  - `u32` packed info: `(compression_method << 16) | size_hint`
  - `u32` uncompressed size (or 1 for directories)
  - `u32` file data offset
- **File Data**: Each file prefixed with "MAGIC NUMBER" (12 bytes)

### Compression

- **Method 0**: Uncompressed, `size_hint` is file size
- **Method 1, 3, 4, 8**: Simple RLE compression (count, value pairs)
- Files with `method > 0` but `uncompressed_size == 0` are raw (not compressed)

## Main Menu Background

The main menu background and related assets are in:
- `media/dibs/mainmenu/mainmenu.bmp` - 640x480 background
- `media/dibs/mainmenu/codexBkg.bmp` - Codex menu background
- `sprites/*.sqc` - Animated sprite sequences

## Extracted from SHELL.CLN

```
235 files extracted successfully
41 directories
```

Key directories:
- `media/dibs/mainmenu/` - Main menu graphics
- `media/dibs/intros/` - Intro screens
- `media/palettes/` - Color palettes
- `sprites/` - Animated elements (.sqc files)
- `skys/` - Sky textures
