//! CLN Archive Extractor for Uprising 2: Lead and Destroy
//!
//! Extracts files from .CLN archive format used by the game.
//!
//! ## Archive Format
//!
//! ### Header
//! - `u32` - Number of entries
//!
//! ### Entry (repeated num_entries times)
//! - `u32` - Path length
//! - `[u8; path_len]` - Path string (Windows-style backslashes)
//! - `u32` - Packed info: `(compression_method << 16) | size_hint`
//!   - method 0 = uncompressed, size_hint = file size
//!   - method 3 = compressed, size_hint = compressed indicator
//! - `u32` - For compressed: uncompressed size. For dirs: 1. For uncompressed files: 0
//! - `u32` - File data offset in archive
//!
//! ### File Data
//! Each file's data is prefixed with "MAGIC NUMBER" (12 bytes), then the actual content.
//! Compressed files (method=3) use a custom compression scheme.

use anyhow::{bail, Context, Result};
use clap::Parser;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC_HEADER: &[u8; 12] = b"MAGIC NUMBER";

#[derive(Parser, Debug)]
#[command(name = "cln_extractor")]
#[command(about = "Extract files from Uprising 2 .CLN archives")]
struct Args {
    /// Input .CLN file
    input: PathBuf,

    /// Output directory (default: input filename without extension)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// List files without extracting
    #[arg(short, long)]
    list: bool,

    /// Verbose output
    #[arg(short, long)]
    verbose: bool,

    /// Extract only files matching this pattern (glob-style)
    #[arg(short, long)]
    filter: Option<String>,
}

#[derive(Debug, Clone)]
struct ClnEntry {
    path: String,
    compression_method: u16,
    size_hint: u16,
    uncompressed_size: u32,
    offset: u32,
    is_directory: bool,
}

impl ClnEntry {
    fn file_size(&self) -> u32 {
        if self.compression_method == 0 {
            self.size_hint as u32
        } else {
            self.uncompressed_size
        }
    }
}

fn parse_entries(data: &[u8]) -> Result<Vec<ClnEntry>> {
    let mut pos = 0;

    // Read header
    if data.len() < 4 {
        bail!("File too small to contain header");
    }
    let num_entries = u32::from_le_bytes(data[pos..pos + 4].try_into()?) as usize;
    pos += 4;

    let mut entries = Vec::with_capacity(num_entries);

    for i in 0..num_entries {
        if pos + 4 > data.len() {
            bail!("Unexpected end of file while reading entry {i} path length");
        }

        // Read path length
        let path_len = u32::from_le_bytes(data[pos..pos + 4].try_into()?) as usize;
        pos += 4;

        if path_len == 0 || path_len > 500 {
            bail!("Invalid path length {path_len} at entry {i}");
        }

        if pos + path_len > data.len() {
            bail!("Unexpected end of file while reading entry {i} path");
        }

        // Read path
        let path_bytes = &data[pos..pos + path_len];
        let path = String::from_utf8_lossy(path_bytes)
            .trim_end_matches('\0')
            .replace('\\', "/"); // Convert to Unix-style paths
        pos += path_len;

        if pos + 12 > data.len() {
            bail!("Unexpected end of file while reading entry {i} metadata");
        }

        // Read metadata
        let packed_info = u32::from_le_bytes(data[pos..pos + 4].try_into()?);
        let w2 = u32::from_le_bytes(data[pos + 4..pos + 8].try_into()?);
        let offset = u32::from_le_bytes(data[pos + 8..pos + 12].try_into()?);
        pos += 12;

        let compression_method = ((packed_info >> 16) & 0xFFFF) as u16;
        let size_hint = (packed_info & 0xFFFF) as u16;

        // Directory detection: w2 == 1 and packed_info == 0
        let is_directory = packed_info == 0 && w2 == 1;

        let uncompressed_size = if is_directory { 0 } else { w2 };

        entries.push(ClnEntry {
            path,
            compression_method,
            size_hint,
            uncompressed_size,
            offset,
            is_directory,
        });
    }

    Ok(entries)
}

/// Decompress data using the CLN RLE compression scheme
///
/// The compression is simple RLE (Run-Length Encoding):
/// - Each pair of bytes is: count (1 byte), value (1 byte)
/// - The value is repeated `count` times
/// - This continues until uncompressed_size bytes are produced
///
/// Format after "MAGIC NUMBER":
/// - Repeated (count, value) pairs
fn decompress_rle(compressed: &[u8], uncompressed_size: usize) -> Result<Vec<u8>> {
    // Skip "MAGIC NUMBER" header
    if compressed.len() < 12 || &compressed[..12] != MAGIC_HEADER {
        bail!("Missing MAGIC NUMBER header in compressed data");
    }

    let data = &compressed[12..];
    let mut output = Vec::with_capacity(uncompressed_size);
    let mut pos = 0;

    // Simple RLE: count, value pairs
    while output.len() < uncompressed_size && pos + 1 < data.len() {
        let count = data[pos] as usize;
        let value = data[pos + 1];
        pos += 2;

        if count == 0 {
            // A count of 0 might signal end of data or be invalid
            // Skip and continue
            continue;
        }

        // Extend output with 'count' copies of 'value'
        let remaining = uncompressed_size - output.len();
        let actual_count = count.min(remaining);
        output.extend(std::iter::repeat(value).take(actual_count));
    }

    // If we didn't get enough data, pad with zeros
    if output.len() < uncompressed_size {
        output.resize(uncompressed_size, 0);
    }

    Ok(output)
}

/// Try to determine file size from file format header (for uncompressed files without size info)
fn detect_file_size_from_header(data: &[u8]) -> Option<usize> {
    if data.len() < 6 {
        return None;
    }

    // BMP: "BM" followed by u32 file size at offset 2
    if data[0..2] == *b"BM" {
        let size = u32::from_le_bytes(data[2..6].try_into().ok()?) as usize;
        if size > 0 && size < 100_000_000 {
            return Some(size);
        }
    }

    // TGA: More complex, but we can try to read it
    // TGA header is 18 bytes minimum
    if data.len() >= 18 {
        let id_length = data[0] as usize;
        let colormap_type = data[1];
        let image_type = data[2];

        // Check for reasonable TGA values
        if colormap_type <= 1 && image_type <= 11 {
            let width = u16::from_le_bytes([data[12], data[13]]) as usize;
            let height = u16::from_le_bytes([data[14], data[15]]) as usize;
            let bpp = data[16] as usize;

            if width > 0 && width <= 4096 && height > 0 && height <= 4096 && bpp > 0 && bpp <= 32 {
                // Estimate size: header + id + colormap + image data
                let image_size = width * height * (bpp / 8);
                let estimated = 18 + id_length + image_size;
                return Some(estimated);
            }
        }
    }

    None
}

fn extract_file(data: &[u8], entry: &ClnEntry, output_path: &Path) -> Result<()> {
    let offset = entry.offset as usize;

    if offset >= data.len() {
        bail!(
            "File offset {} is beyond archive size {}",
            offset,
            data.len()
        );
    }

    // Create parent directories
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    // Check for MAGIC NUMBER header
    let has_magic = offset + 12 <= data.len() && &data[offset..offset + 12] == MAGIC_HEADER;
    let data_start = if has_magic { offset + 12 } else { offset };

    let file_data = if entry.compression_method == 0 {
        // Method 0: Uncompressed file, size is in size_hint
        let file_size = entry.size_hint as usize;
        let end = data_start + file_size;

        if end > data.len() {
            bail!(
                "File data extends beyond archive: {} + {} > {}",
                data_start,
                file_size,
                data.len()
            );
        }

        data[data_start..end].to_vec()
    } else if entry.uncompressed_size > 0 {
        // Method > 0 with uncompressed_size: RLE compressed
        // Read enough compressed data
        let max_compressed_size = (entry.uncompressed_size as usize).saturating_mul(2);
        let available = data.len().saturating_sub(offset);
        let read_size = max_compressed_size.min(available);

        let compressed = &data[offset..offset + read_size];
        decompress_rle(compressed, entry.uncompressed_size as usize)?
    } else {
        // Method > 0 but uncompressed_size == 0: Raw file with method flag
        // The file is NOT compressed, but stored with MAGIC NUMBER prefix
        // We need to detect the file size from the file format header

        let remaining = &data[data_start..];

        if let Some(detected_size) = detect_file_size_from_header(remaining) {
            let end = data_start + detected_size;
            if end <= data.len() {
                data[data_start..end].to_vec()
            } else {
                // Use available data if detected size is too large
                remaining.to_vec()
            }
        } else {
            // Can't detect size - this shouldn't happen for well-formed files
            // Return what we can as raw data (up to a reasonable limit)
            let max_size = 1024 * 1024; // 1 MB max
            let size = remaining.len().min(max_size);
            remaining[..size].to_vec()
        }
    };

    // Write file
    let mut file = File::create(output_path)?;
    file.write_all(&file_data)?;

    Ok(())
}

fn matches_filter(path: &str, filter: &Option<String>) -> bool {
    match filter {
        None => true,
        Some(pattern) => {
            let pattern = pattern.to_lowercase();
            let path_lower = path.to_lowercase();

            if pattern.contains('*') {
                // Simple glob matching
                let parts: Vec<&str> = pattern.split('*').collect();
                if parts.len() == 2 {
                    let (prefix, suffix) = (parts[0], parts[1]);
                    path_lower.starts_with(prefix) && path_lower.ends_with(suffix)
                } else {
                    path_lower.contains(&pattern.replace('*', ""))
                }
            } else {
                path_lower.contains(&pattern)
            }
        }
    }
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Read input file
    let data = fs::read(&args.input)
        .with_context(|| format!("Failed to read input file: {:?}", args.input))?;

    println!("Reading archive: {:?}", args.input);
    println!("Archive size: {} bytes", data.len());

    // Parse entries
    let entries = parse_entries(&data)?;
    println!("Found {} entries", entries.len());

    // Separate files and directories
    let files: Vec<_> = entries
        .iter()
        .filter(|e| !e.is_directory)
        .filter(|e| matches_filter(&e.path, &args.filter))
        .collect();
    let dirs: Vec<_> = entries.iter().filter(|e| e.is_directory).collect();

    println!(
        "  {} directories, {} files",
        dirs.len(),
        entries.len() - dirs.len()
    );
    if args.filter.is_some() {
        println!("  {} files match filter", files.len());
    }

    if args.list {
        // List mode - just print files
        println!("\nFiles:");
        for entry in &files {
            let method = if entry.compression_method == 0 {
                "raw"
            } else {
                "compressed"
            };
            println!(
                "  {} ({}, {} bytes, offset 0x{:x})",
                entry.path,
                method,
                entry.file_size(),
                entry.offset
            );
        }
        println!("\nDirectories:");
        for entry in &dirs {
            println!("  {}", entry.path);
        }
        return Ok(());
    }

    // Extract mode
    let output_dir = args.output.unwrap_or_else(|| {
        let stem = args.input.file_stem().unwrap_or_default();
        PathBuf::from(format!("{}_extracted", stem.to_string_lossy()))
    });

    println!("\nExtracting to: {:?}", output_dir);
    fs::create_dir_all(&output_dir)?;

    // Create directories first
    for entry in &dirs {
        let dir_path = output_dir.join(&entry.path);
        fs::create_dir_all(&dir_path)?;
        if args.verbose {
            println!("  DIR: {}", entry.path);
        }
    }

    // Extract files
    let mut success = 0;
    let mut failed = 0;

    for entry in &files {
        let output_path = output_dir.join(&entry.path);

        match extract_file(&data, entry, &output_path) {
            Ok(()) => {
                success += 1;
                if args.verbose {
                    println!("  OK: {} ({} bytes)", entry.path, entry.file_size());
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("  FAIL: {} - {}", entry.path, e);
            }
        }
    }

    println!("\nExtraction complete:");
    println!("  Success: {}", success);
    if failed > 0 {
        println!("  Failed: {}", failed);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_matching() {
        assert!(matches_filter("media/dibs/mainmenu/test.bmp", &None));
        assert!(matches_filter(
            "media/dibs/mainmenu/test.bmp",
            &Some("mainmenu".to_string())
        ));
        assert!(matches_filter(
            "media/dibs/mainmenu/test.bmp",
            &Some("*.bmp".to_string())
        ));
        assert!(!matches_filter(
            "media/dibs/mainmenu/test.bmp",
            &Some("*.tga".to_string())
        ));
    }
}
