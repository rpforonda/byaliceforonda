//! Reads the filament weight and estimated print time that PrusaSlicer writes into its output,
//! plain G-code or binary G-code (`.bgcode`), to price a 3D print on the admin page. Only these
//! two numbers are read; the file itself isn't sent anywhere. Plain Rust, no libraries.
//!
//! - Plain G-code: comment lines near the end, like `; filament used [g] = 60.12` and
//!   `; estimated printing time (normal mode) = 4h 5m 3s`.
//! - Binary G-code: the same keys, as `key=value` lines in the file's metadata blocks, which
//!   come before the G-code. PrusaSlicer stores those blocks uncompressed by default; a
//!   compressed one is reported rather than read.

/// What the slicer says the print takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceInfo {
    pub grams: f64,
    pub seconds: u64,
}

/// How much of the end of a plain G-code file to read: the summary sits just before the
/// slicer's settings, a few hundred lines from the end.
pub const TEXT_TAIL_BYTES: usize = 1 << 20;
/// How much of the start of a binary G-code file to read: its metadata and thumbnails come
/// before the G-code.
pub const BINARY_HEAD_BYTES: usize = 8 << 20;

const MAGIC: &[u8; 4] = b"GCDE";
const BLOCK_FILE_METADATA: u16 = 0;
const BLOCK_GCODE: u16 = 1;
const BLOCK_PRINTER_METADATA: u16 = 3;
const BLOCK_PRINT_METADATA: u16 = 4;
const BLOCK_THUMBNAIL: u16 = 5;
const ENCODING_INI: u16 = 0;

const KEY_TOTAL_GRAMS: &str = "total filament used [g]";
const KEY_GRAMS: &str = "filament used [g]";
const KEY_TIME: &str = "estimated printing time (normal mode)";

/// Whether these first bytes start a binary G-code file.
pub fn is_binary(head: &[u8]) -> bool {
    head.starts_with(MAGIC)
}

/// Reads binary G-code from its start (all of it, or at least [`BINARY_HEAD_BYTES`]).
pub fn read_binary(bytes: &[u8]) -> Result<SliceInfo, String> {
    if !is_binary(bytes) || bytes.len() < 10 {
        return Err("That isn't a binary G-code file.".into());
    }
    let checksum_len = match u16_at(bytes, 8) {
        Some(0) => 0,
        Some(1) => 4,
        _ => return Err("That binary G-code file uses a format this page doesn't know.".into()),
    };
    let mut found = Found::default();
    let mut compressed = false;
    let mut pos = 10;
    while let (Some(kind), Some(compression), Some(size)) = (
        u16_at(bytes, pos),
        u16_at(bytes, pos + 2),
        u32_at(bytes, pos + 4),
    ) {
        if kind == BLOCK_GCODE {
            break;
        }
        let (header_len, data_len) = if compression == 0 {
            (8, size)
        } else {
            match u32_at(bytes, pos + 8) {
                Some(stored) => (12, stored),
                None => break,
            }
        };
        let params_len = if kind == BLOCK_THUMBNAIL { 6 } else { 2 };
        let data_start = pos + header_len + params_len;
        let Some(data_end) = usize::try_from(data_len)
            .ok()
            .and_then(|n| data_start.checked_add(n))
        else {
            break;
        };
        let is_metadata = matches!(
            kind,
            BLOCK_FILE_METADATA | BLOCK_PRINTER_METADATA | BLOCK_PRINT_METADATA
        );
        if is_metadata {
            if compression != 0 {
                compressed = true;
            } else if let (Some(ENCODING_INI), Some(data)) = (
                u16_at(bytes, pos + header_len),
                bytes.get(data_start..data_end),
            ) {
                let text = String::from_utf8_lossy(data);
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once('=') {
                        found.take(k.trim(), v.trim());
                    }
                }
            }
        }
        if data_end > bytes.len() {
            break;
        }
        pos = data_end + checksum_len;
    }
    found.finish().map_err(|missing| {
        if compressed {
            "This binary G-code stores its details compressed, which this page can't read. \
             Export plain G-code instead: in PrusaSlicer, untick \"Supports binary G-code\" \
             under Printer Settings, General, Firmware, then export again."
                .into()
        } else {
            missing
        }
    })
}

/// Reads plain G-code from the end of the file (all of it, or the last [`TEXT_TAIL_BYTES`]).
pub fn read_text(bytes: &[u8]) -> Result<SliceInfo, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut found = Found::default();
    for line in text.lines() {
        if let Some((k, v)) = line
            .trim_start()
            .strip_prefix(';')
            .and_then(|c| c.split_once('='))
        {
            found.take(k.trim(), v.trim());
        }
    }
    found.finish()
}

/// The values seen so far. A total wins over the per-extruder list.
#[derive(Default)]
struct Found {
    total_grams: Option<f64>,
    grams: Option<f64>,
    seconds: Option<u64>,
}

impl Found {
    fn take(&mut self, key: &str, value: &str) {
        match key {
            KEY_TOTAL_GRAMS => self.total_grams = parse_grams(value).or(self.total_grams),
            KEY_GRAMS => {
                // One number per extruder, comma-separated.
                let parts: Option<Vec<f64>> = value.split(',').map(parse_grams).collect();
                if let Some(parts) = parts {
                    self.grams = Some(parts.iter().sum());
                }
            }
            KEY_TIME => self.seconds = parse_duration(value).or(self.seconds),
            _ => {}
        }
    }

    fn finish(self) -> Result<SliceInfo, String> {
        let grams = self.total_grams.or(self.grams).ok_or_else(|| {
            "Couldn't find the filament weight in that file. Use the G-code PrusaSlicer exports."
                .to_string()
        })?;
        let seconds = self.seconds.ok_or_else(|| {
            "Couldn't find the print time in that file. Use the G-code PrusaSlicer exports."
                .to_string()
        })?;
        Ok(SliceInfo { grams, seconds })
    }
}

fn parse_grams(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|g| g.is_finite() && *g >= 0.0)
}

/// "1d 2h 3m 4s", "4h 5m 3s" or "40m 2s" into seconds.
pub fn parse_duration(s: &str) -> Option<u64> {
    let mut total: u64 = 0;
    let mut any = false;
    for part in s.split_whitespace() {
        let unit = part.chars().last()?;
        let n: u64 = part.get(..part.len() - unit.len_utf8())?.parse().ok()?;
        let scale = match unit {
            'd' => 86_400,
            'h' => 3_600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(scale)?)?;
        any = true;
    }
    any.then_some(total)
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
