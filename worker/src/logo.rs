//! The Hoksi Haus logo for the invoice PDF, read from the site's own SVG so there is one source.
//!
//! The SVG holds only filled paths with absolute M, L, H, V, C and Z commands; this turns them into
//! PDF path operators. Anything else in a path makes the logo drop out of the PDF rather than
//! print wrongly.

use pdf_writer::Content;

static LOGO_SVG: &str = include_str!("../../public/assets/hoksi/hoksi-haus-logo.svg");

#[derive(Debug, Clone, Copy, PartialEq)]
enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic([f32; 6]),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
struct Shape {
    rgb: [f32; 3],
    segs: Vec<Seg>,
}

/// The parsed logo, cropped to its drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Logo {
    shapes: Vec<Shape>,
    min: (f32, f32),
    /// Width and height of the drawing, in SVG units.
    pub w: f32,
    pub h: f32,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

fn hex_rgb(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([
        ((n >> 16) & 0xFF) as f32 / 255.0,
        ((n >> 8) & 0xFF) as f32 / 255.0,
        (n & 0xFF) as f32 / 255.0,
    ])
}

/// Splits path data into commands and numbers.
fn tokens(d: &str) -> Option<Vec<Result<char, f32>>> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_whitespace() || c == ',' {
            i += 1;
        } else if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            out.push(Ok(c));
            i += 1;
        } else {
            let start = i;
            if c == '-' || c == '+' {
                i += 1;
            }
            let mut dot = false;
            while i < b.len() {
                let x = b[i] as char;
                if x.is_ascii_digit() {
                    i += 1;
                } else if x == '.' && !dot {
                    dot = true;
                    i += 1;
                } else if (x == 'e' || x == 'E') && i > start {
                    i += 1;
                    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if i == start {
                return None;
            }
            out.push(Err(d[start..i].parse().ok()?));
        }
    }
    Some(out)
}

fn path(d: &str) -> Option<Vec<Seg>> {
    let toks = tokens(d)?;
    let mut segs = Vec::new();
    let mut i = 0;
    let mut cmd = ' ';
    let mut cur = (0.0f32, 0.0f32);
    let num = |i: &mut usize| -> Option<f32> {
        match toks.get(*i)? {
            Err(n) => {
                *i += 1;
                Some(*n)
            }
            Ok(_) => None,
        }
    };
    while i < toks.len() {
        if let Ok(c) = toks[i] {
            cmd = c;
            i += 1;
            if cmd == 'Z' || cmd == 'z' {
                segs.push(Seg::Close);
                continue;
            }
        }
        match cmd {
            'M' => {
                cur = (num(&mut i)?, num(&mut i)?);
                segs.push(Seg::Move(cur.0, cur.1));
                cmd = 'L';
            }
            'L' => {
                cur = (num(&mut i)?, num(&mut i)?);
                segs.push(Seg::Line(cur.0, cur.1));
            }
            'H' => {
                cur.0 = num(&mut i)?;
                segs.push(Seg::Line(cur.0, cur.1));
            }
            'V' => {
                cur.1 = num(&mut i)?;
                segs.push(Seg::Line(cur.0, cur.1));
            }
            'C' => {
                let mut p = [0.0; 6];
                for v in &mut p {
                    *v = num(&mut i)?;
                }
                cur = (p[4], p[5]);
                segs.push(Seg::Cubic(p));
            }
            _ => return None,
        }
    }
    Some(segs)
}

impl Logo {
    /// The Hoksi Haus logo, or `None` if its SVG can't be read.
    pub fn hoksi() -> Option<Logo> {
        Logo::parse(LOGO_SVG)
    }

    fn parse(svg: &str) -> Option<Logo> {
        let mut shapes = Vec::new();
        for chunk in svg.split("<path").skip(1) {
            let tag = &chunk[..chunk.find('>')?];
            let tag = format!(" {}", tag.trim_start());
            let fill = attr(&tag, "fill").unwrap_or("#000000");
            if fill == "none" {
                continue;
            }
            shapes.push(Shape {
                rgb: hex_rgb(fill)?,
                segs: path(attr(&tag, "d")?)?,
            });
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut see = |x: f32, y: f32| {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        };
        for s in &shapes {
            for seg in &s.segs {
                match *seg {
                    Seg::Move(x, y) | Seg::Line(x, y) => see(x, y),
                    Seg::Cubic(p) => {
                        see(p[0], p[1]);
                        see(p[2], p[3]);
                        see(p[4], p[5]);
                    }
                    Seg::Close => {}
                }
            }
        }
        (x1 > x0 && y1 > y0).then_some(Logo {
            shapes,
            min: (x0, y0),
            w: x1 - x0,
            h: y1 - y0,
        })
    }

    /// The drawing as a Form XObject's content: `w` by `h` units, origin bottom left.
    pub fn content(&self) -> Vec<u8> {
        let mut c = Content::new();
        c.transform([1.0, 0.0, 0.0, -1.0, -self.min.0, self.min.1 + self.h]);
        for s in &self.shapes {
            c.set_fill_rgb(s.rgb[0], s.rgb[1], s.rgb[2]);
            for seg in &s.segs {
                match *seg {
                    Seg::Move(x, y) => {
                        c.move_to(x, y);
                    }
                    Seg::Line(x, y) => {
                        c.line_to(x, y);
                    }
                    Seg::Cubic(p) => {
                        c.cubic_to(p[0], p[1], p[2], p[3], p[4], p[5]);
                    }
                    Seg::Close => {
                        c.close_path();
                    }
                }
            }
            c.fill_nonzero();
        }
        c.finish().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_site_logo() {
        let logo = Logo::hoksi().expect("the logo parses");
        assert_eq!(logo.shapes.len(), 27);
        assert!(logo.w > 100.0 && logo.h > 100.0);
        assert!(!logo.content().is_empty());
    }

    #[test]
    fn parses_numbers_and_commands() {
        let segs = path("M1-2L.5.5H3V-1e1C0,0 1 1 2 2Z").unwrap();
        assert_eq!(
            segs,
            vec![
                Seg::Move(1.0, -2.0),
                Seg::Line(0.5, 0.5),
                Seg::Line(3.0, 0.5),
                Seg::Line(3.0, -10.0),
                Seg::Cubic([0.0, 0.0, 1.0, 1.0, 2.0, 2.0]),
                Seg::Close,
            ]
        );
        assert!(path("M0 0 a1 1 0 0 0 2 2").is_none());
    }
}
