#[path = "../app/src/gcode.rs"]
mod gcode;

use gcode::{SliceInfo, parse_duration, read_binary, read_text};

#[test]
fn text_prefers_total_and_normal_mode_regardless_of_key_order() {
    let data = b"G28\r\n; total filament used [g] = 60.12\r\n; filament used [g] = 20, 80\r\n; estimated printing time (silent mode) = 1s\r\n; estimated printing time (normal mode) = 4h 5m 3s\r\n";
    assert_eq!(
        read_text(data).unwrap(),
        SliceInfo {
            grams: 60.12,
            seconds: 14_703
        }
    );
}
#[test]
fn text_sums_all_extruders_and_refuses_incomplete_metadata() {
    assert_eq!(
        read_text(
            b"; filament used [g] = 10.25, 20.5\n; estimated printing time (normal mode) = 15m\n"
        )
        .unwrap(),
        SliceInfo {
            grams: 30.75,
            seconds: 900
        }
    );
    for data in [
        &b"; filament used [g] = 10.25, banana\n; estimated printing time (normal mode) = 15m\n"[..],
        &b"; filament used [g] = NaN\n; estimated printing time (normal mode) = 15m\n"[..],
        &b"; filament used [g] = 10.25\n"[..],
        &b"; estimated printing time (normal mode) = 15m\n"[..],
    ] {
        assert!(read_text(data).is_err());
    }
}
#[test]
fn duration_checks_unit_and_overflow() {
    assert_eq!(parse_duration("1d 2h 3m 4s"), Some(93_784));
    assert_eq!(parse_duration("4h 5m 3s"), Some(14_703));
    for bad in [
        "",
        "3w",
        "3秒",
        "-1m",
        "18446744073709551615h",
        "18446744073709551615s 1s",
    ] {
        assert_eq!(parse_duration(bad), None, "{bad:?}");
    }
}
fn file(crc: bool) -> Vec<u8> {
    let mut b = b"GCDE".to_vec();
    b.extend(1u32.to_le_bytes());
    b.extend(u16::from(crc).to_le_bytes());
    b
}
fn block(b: &mut Vec<u8>, kind: u16, compression: u16, payload: &[u8], crc: bool) {
    b.extend(kind.to_le_bytes());
    b.extend(compression.to_le_bytes());
    let len = u32::try_from(payload.len()).unwrap();
    b.extend(len.to_le_bytes());
    if compression != 0 {
        b.extend(len.to_le_bytes());
    }
    b.extend([0].repeat(if kind == 5 { 6 } else { 2 }));
    b.extend(payload);
    if crc {
        b.extend([0; 4]);
    } // Parser skips CRC trailers; this test doesn't validate them.
}
#[test]
fn binary_offsets_skip_thumbnail_and_optional_trailers_and_stop_at_gcode() {
    for crc in [false, true] {
        let mut b = file(crc);
        block(&mut b, 0, 0, b"filament used [g]=10,20\n", crc);
        block(&mut b, 5, 0, b"thumbnail bytes", crc);
        block(&mut b, 3, 0, b"total filament used [g]=60.12\n", crc);
        block(
            &mut b,
            4,
            0,
            b"estimated printing time (normal mode)=4h 5m 3s\n",
            crc,
        );
        block(&mut b, 1, 0, b"G28\n", crc);
        block(
            &mut b,
            4,
            0,
            b"estimated printing time (normal mode)=1s\n",
            crc,
        );
        assert_eq!(
            read_binary(&b).unwrap(),
            SliceInfo {
                grams: 60.12,
                seconds: 14_703
            }
        );
    }
}
#[test]
fn incomplete_or_compressed_only_metadata_does_not_quote() {
    let mut b = file(false);
    block(&mut b, 0, 1, b"compressed fixture", false);
    let e = read_binary(&b).unwrap_err();
    assert!(e.contains("plain G-code"), "{e}");
    let mut b = file(false);
    block(&mut b, 0, 0, b"filament used [g]=15\n", false);
    block(
        &mut b,
        4,
        0,
        b"estimated printing time (normal mode)=15m\n",
        false,
    );
    for cut in 0..b.len() {
        assert!(read_binary(&b[..cut]).is_err(), "cut {cut}");
    }
    b[8] = 9;
    assert!(read_binary(&b).is_err());
}
