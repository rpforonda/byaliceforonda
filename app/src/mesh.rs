//! 3D proofs: reads an STL file on the admin page and packs it into a small mesh format that fits
//! a D1 row, and unpacks it again for the viewer. Plain Rust, no libraries.
//!
//! The format ([`orders::MODEL_PROOF_TYPE`]), little-endian:
//! - `b"HHM1"`, then vertex count and triangle count (u32 each)
//! - the model's bounding box: min x, y, z and max x, y, z (f32 each, in the STL's units, mm)
//! - each vertex as three u16, its position within the box (0 = min, 65535 = max)
//! - each triangle's three vertex numbers, written as the difference from the previous number
//!   (zigzag varint), which keeps them to a byte or two because welded vertices are numbered in
//!   the order the triangles first use them
//!
//! On a 20 cm piece one step of the u16 grid is about 3 µm, far below what the printer can show.

use std::collections::HashMap;

pub const MAGIC: &[u8; 4] = b"HHM1";
const HEADER: usize = 4 + 4 + 4 + 6 * 4;
/// Largest STL the admin page reads.
pub const MAX_STL_BYTES: usize = 40_000_000;

/// A mesh ready to draw: positions in mm, centered on the origin, and triangle vertex numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    /// Width, depth and height of the piece, in mm.
    pub size: [f32; 3],
}

/// Reads a binary or ASCII STL into triangles (nine coordinates each).
pub fn parse_stl(bytes: &[u8]) -> Result<Vec<[f32; 9]>, String> {
    if bytes.len() > MAX_STL_BYTES {
        return Err(format!(
            "That STL is {:.0} MB; the largest this page reads is {:.0} MB.",
            bytes.len() as f64 / 1e6,
            MAX_STL_BYTES as f64 / 1e6
        ));
    }
    if bytes.len() >= 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if n > 0 && n.checked_mul(50).and_then(|b| b.checked_add(84)) == Some(bytes.len()) {
            let mut tris = Vec::with_capacity(n);
            for t in 0..n {
                let base = 84 + t * 50 + 12; // skip the stored normal
                let mut tri = [0f32; 9];
                for (i, v) in tri.iter_mut().enumerate() {
                    let o = base + i * 4;
                    *v = f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
                }
                tris.push(tri);
            }
            return check(tris);
        }
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "That file isn't an STL this page can read.".to_string())?;
    if !text.trim_start().starts_with("solid") {
        return Err("That file isn't an STL this page can read.".into());
    }
    let mut tris = Vec::new();
    let mut tri = [0f32; 9];
    let mut k = 0;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some("vertex") {
            continue;
        }
        for _ in 0..3 {
            let v: f32 = words
                .next()
                .and_then(|w| w.parse().ok())
                .ok_or_else(|| "The STL has a vertex it can't read.".to_string())?;
            tri[k] = v;
            k += 1;
        }
        if k == 9 {
            tris.push(tri);
            k = 0;
        }
    }
    check(tris)
}

fn check(tris: Vec<[f32; 9]>) -> Result<Vec<[f32; 9]>, String> {
    if tris.is_empty() {
        return Err("The STL has no triangles.".into());
    }
    if tris.iter().flatten().any(|v| !v.is_finite()) {
        return Err("The STL has a vertex that isn't a number.".into());
    }
    Ok(tris)
}

/// Packs triangles into the proof format. Vertices that land on the same grid point are merged
/// and triangles that collapse to a line are dropped.
pub fn encode(tris: &[[f32; 9]]) -> Result<Vec<u8>, String> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for t in tris {
        for v in 0..3 {
            for a in 0..3 {
                min[a] = min[a].min(t[v * 3 + a]);
                max[a] = max[a].max(t[v * 3 + a]);
            }
        }
    }
    if !min.iter().chain(&max).all(|v| v.is_finite()) {
        return Err("The STL has no triangles.".into());
    }
    let q = |v: f32, a: usize| -> u16 {
        let span = max[a] - min[a];
        if span <= 0.0 {
            0
        } else {
            (((v - min[a]) / span) * 65535.0)
                .round()
                .clamp(0.0, 65535.0) as u16
        }
    };
    let mut ids: HashMap<[u16; 3], u32> = HashMap::new();
    let mut verts: Vec<[u16; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(tris.len() * 3);
    for t in tris {
        let mut tri = [0u32; 3];
        for v in 0..3 {
            let key = [q(t[v * 3], 0), q(t[v * 3 + 1], 1), q(t[v * 3 + 2], 2)];
            tri[v] = *ids.entry(key).or_insert_with(|| {
                verts.push(key);
                (verts.len() - 1) as u32
            });
        }
        if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
            indices.extend_from_slice(&tri);
        }
    }
    if indices.is_empty() {
        return Err("The STL's triangles are all too small to show.".into());
    }
    let mut out = Vec::with_capacity(HEADER + verts.len() * 6 + indices.len() * 2);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(verts.len() as u32).to_le_bytes());
    out.extend_from_slice(&((indices.len() / 3) as u32).to_le_bytes());
    for v in min.iter().chain(&max) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in &verts {
        for c in v {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    let mut prev: i64 = 0;
    for &i in &indices {
        let d = i as i64 - prev;
        prev = i as i64;
        let mut z = ((d << 1) ^ (d >> 63)) as u64;
        loop {
            let b = (z & 0x7f) as u8;
            z >>= 7;
            if z == 0 {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
    }
    Ok(out)
}

/// Unpacks the proof format, centering the piece on the origin.
pub fn decode(bytes: &[u8]) -> Result<Mesh, String> {
    const BAD: &str = "The 3D proof is damaged.";
    if bytes.len() < HEADER || &bytes[..4] != MAGIC {
        return Err(BAD.into());
    }
    let u32_at =
        |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    let f32_at =
        |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    let nv = u32_at(4) as usize;
    let nt = u32_at(8) as usize;
    let mut min = [0f32; 3];
    let mut max = [0f32; 3];
    for a in 0..3 {
        min[a] = f32_at(12 + a * 4);
        max[a] = f32_at(24 + a * 4);
    }
    let pos_end = nv
        .checked_mul(6)
        .and_then(|p| p.checked_add(HEADER))
        .filter(|&e| e <= bytes.len())
        .ok_or(BAD)?;
    // at least one byte per index
    if nt.checked_mul(3).is_none_or(|n| n > bytes.len() - pos_end) {
        return Err(BAD.into());
    }
    let center: Vec<f32> = (0..3).map(|a| (min[a] + max[a]) / 2.0).collect();
    let mut positions = Vec::with_capacity(nv * 3);
    for v in 0..nv {
        for a in 0..3 {
            let o = HEADER + v * 6 + a * 2;
            let qv = u16::from_le_bytes([bytes[o], bytes[o + 1]]) as f32 / 65535.0;
            positions.push(min[a] + qv * (max[a] - min[a]) - center[a]);
        }
    }
    let mut indices = Vec::with_capacity(nt * 3);
    let mut prev: i64 = 0;
    let mut o = pos_end;
    for _ in 0..nt * 3 {
        let mut z: u64 = 0;
        let mut shift = 0;
        loop {
            let b = *bytes.get(o).ok_or(BAD)?;
            o += 1;
            z |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 63 {
                return Err(BAD.into());
            }
        }
        let d = (z >> 1) as i64 ^ -((z & 1) as i64);
        prev += d;
        if prev < 0 || prev as usize >= nv {
            return Err(BAD.into());
        }
        indices.push(prev as u32);
    }
    Ok(Mesh {
        positions,
        indices,
        size: [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 20 × 10 × 5 mm box as a binary STL: 12 triangles.
    fn box_stl() -> Vec<u8> {
        let p = |i: usize| -> [f32; 3] {
            [
                if i & 1 == 0 { 0.0 } else { 20.0 },
                if i & 2 == 0 { 0.0 } else { 10.0 },
                if i & 4 == 0 { 0.0 } else { 5.0 },
            ]
        };
        let faces: [[usize; 3]; 12] = [
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ];
        let mut b = vec![0u8; 80];
        b.extend_from_slice(&12u32.to_le_bytes());
        for f in faces {
            b.extend_from_slice(&[0u8; 12]);
            for i in f {
                for c in p(i) {
                    b.extend_from_slice(&c.to_le_bytes());
                }
            }
            b.extend_from_slice(&[0, 0]);
        }
        b
    }

    #[test]
    fn binary_box_round_trips() {
        let tris = parse_stl(&box_stl()).unwrap();
        assert_eq!(tris.len(), 12);
        let packed = encode(&tris).unwrap();
        // 8 welded vertices, small indices
        assert!(packed.len() < HEADER + 8 * 6 + 36 * 2, "{}", packed.len());
        let m = decode(&packed).unwrap();
        assert_eq!(m.positions.len(), 8 * 3);
        assert_eq!(m.indices.len(), 36);
        assert_eq!(m.size, [20.0, 10.0, 5.0]);
        // centered
        let xs: Vec<f32> = m.positions.iter().step_by(3).copied().collect();
        assert!(xs.iter().any(|&x| (x + 10.0).abs() < 1e-3));
        assert!(xs.iter().any(|&x| (x - 10.0).abs() < 1e-3));
    }

    #[test]
    fn ascii_stl_reads() {
        let s = "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";
        let tris = parse_stl(s.as_bytes()).unwrap();
        assert_eq!(tris, vec![[0., 0., 0., 1., 0., 0., 0., 1., 0.]]);
        let m = decode(&encode(&tris).unwrap()).unwrap();
        assert_eq!(m.indices, vec![0, 1, 2]);
    }

    #[test]
    fn junk_is_refused() {
        assert!(parse_stl(b"hello").is_err());
        assert!(parse_stl(b"solid x\nendsolid x").is_err());
        assert!(decode(b"HHM1").is_err());
        let mut packed = encode(&parse_stl(&box_stl()).unwrap()).unwrap();
        packed.truncate(packed.len() - 5);
        assert!(decode(&packed).is_err());
        // an index past the vertex count
        let mut bad = encode(&parse_stl(&box_stl()).unwrap()).unwrap();
        let last = bad.len() - 1;
        bad[last] = 0x7e;
        assert!(decode(&bad).is_err());
    }

    #[test]
    fn big_mesh_stays_compact() {
        // a 200 × 200 grid surface: 80,000 triangles
        let n = 200;
        let mut tris = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let (x0, y0, x1, y1) = (x as f32, y as f32, (x + 1) as f32, (y + 1) as f32);
                let z = |a: f32, b: f32| (a * 0.1).sin() + (b * 0.1).cos();
                tris.push([x0, y0, z(x0, y0), x1, y0, z(x1, y0), x0, y1, z(x0, y1)]);
                tris.push([x1, y0, z(x1, y0), x1, y1, z(x1, y1), x0, y1, z(x0, y1)]);
            }
        }
        let packed = encode(&tris).unwrap();
        // binary STL would be 4 MB
        assert!(packed.len() < 700_000, "{}", packed.len());
        let m = decode(&packed).unwrap();
        assert_eq!(m.indices.len(), tris.len() * 3);
    }
}
