use orders::MAX_3D_PRINT_COLORS;
use orders::filament::{
    FilamentColor, FilamentList, FilamentType, MAX_COLORS_PER_TYPE, MAX_FILAMENT_NAME,
    MAX_FILAMENT_TYPES, can_add_color, is_hex_color,
};

fn color(name: &str, hex: &str, in_stock: bool) -> FilamentColor {
    FilamentColor {
        name: name.into(),
        hex: hex.into(),
        in_stock,
    }
}

fn material(name: &str, colors: Vec<FilamentColor>) -> FilamentType {
    FilamentType {
        name: name.into(),
        colors,
    }
}

fn stock() -> FilamentList {
    FilamentList {
        types: vec![
            material(
                " PLA ",
                vec![
                    color(" Ocean Blue ", "#AA00FF", true),
                    color("Sold out", "#000000", false),
                ],
            ),
            material("PETG", vec![color("Copper", "#aa9955", true)]),
            material("TPU", vec![color("White", "#ffffff", false)]),
            material("Empty", vec![]),
        ],
    }
}

#[test]
fn filament_catalog_rejects_invalid_names_duplicate_names_and_swatches() {
    let palette = stock();
    assert!(palette.validate().is_empty());
    let long = "é".repeat(MAX_FILAMENT_NAME + 1);
    for name in ["  ", long.as_str()] {
        let mut bad = palette.clone();
        bad.types[0].name = name.into();
        assert_eq!(bad.validate().len(), 1, "invalid type: {name:?}");
        let mut bad = palette.clone();
        bad.types[0].colors[0].name = name.into();
        assert_eq!(bad.validate().len(), 1, "invalid color: {name:?}");
    }
    let mut bad = palette.clone();
    bad.types[1].name = " pla ".into();
    assert_eq!(bad.validate().len(), 1);
    let mut bad = palette.clone();
    bad.types[0].colors[1].name = " ocean BLUE ".into();
    assert_eq!(bad.validate().len(), 1);
    let mut bad = palette.clone();
    bad.types[0].colors[0].hex = "#gg0000".into();
    assert_eq!(bad.validate().len(), 1);

    let mut at_name_limit = palette;
    at_name_limit.types[0].name = "é".repeat(MAX_FILAMENT_NAME);
    at_name_limit.types[0].colors[0].name = "é".repeat(MAX_FILAMENT_NAME);
    assert!(at_name_limit.validate().is_empty());
}

#[test]
fn stock_catalog_accepts_limits_and_rejects_only_the_overflow() {
    let mut list = FilamentList {
        types: (0..MAX_FILAMENT_TYPES)
            .map(|i| material(&format!("Type {i}"), Vec::new()))
            .collect(),
    };
    list.types[0].colors = (0..MAX_COLORS_PER_TYPE)
        .map(|i| color(&format!("Color {i}"), "#aabbcc", true))
        .collect();
    assert!(list.validate().is_empty());
    let mut extra_type = list.clone();
    extra_type.types.push(material("Extra type", Vec::new()));
    assert_eq!(extra_type.validate().len(), 1);
    list.types[0]
        .colors
        .push(color("Extra color", "#aabbcc", true));
    assert_eq!(list.validate().len(), 1);
}

#[test]
fn tidy_and_public_preserve_order_and_stock_boundaries() {
    let clean = stock().tidy();
    assert_eq!(clean.types[0].name, "PLA");
    assert_eq!(
        clean.types[0].colors[0],
        color("Ocean Blue", "#aa00ff", true)
    );
    assert_eq!(clean.types[0].colors[1].name, "Sold out");
    assert_eq!(clean.find(" pLa ").map(|m| m.name.as_str()), Some("PLA"));
    assert!(clean.find("unknown").is_none());
    assert!(clean.offered());
    let published = clean.public();
    assert_eq!(
        published.types,
        vec![
            material("PLA", vec![color("Ocean Blue", "#aa00ff", true)]),
            material("PETG", vec![color("Copper", "#aa9955", true)]),
        ]
    );
    assert_eq!(clean.types.len(), 4);
}

#[test]
fn choice_rejects_wrong_type_wrong_stock_and_duplicate_colors() {
    let list = stock();
    for (name, colors, expected) in [
        (" pla ", vec![" OCEAN BLUE "], None),
        ("", vec!["Ocean Blue"], Some("print_material")),
        ("unknown", vec!["Ocean Blue"], Some("print_material")),
        ("TPU", vec!["White"], Some("print_material")),
        ("Empty", vec!["White"], Some("print_material")),
        ("PLA", vec!["Sold out"], Some("print_colors")),
        ("PLA", vec!["Copper"], Some("print_colors")),
        (
            "PLA",
            vec!["Ocean Blue", " ocean BLUE "],
            Some("print_colors"),
        ),
    ] {
        let colors: Vec<_> = colors.into_iter().map(String::from).collect();
        let errors = list.check_choice(name, &colors);
        assert_eq!(
            errors.iter().map(|e| e.field.as_str()).collect::<Vec<_>>(),
            expected.into_iter().collect::<Vec<_>>(),
            "{name:?}: {colors:?}"
        );
    }
    let nothing = FilamentList {
        types: vec![material("TPU", vec![color("White", "#ffffff", false)])],
    };
    for list in [nothing, FilamentList::default()] {
        assert!(!list.offered());
        assert!(list.public().types.is_empty());
        assert!(
            list.check_choice("unlisted", &["any colour".into()])
                .is_empty()
        );
    }
}

#[test]
fn swatch_and_ui_selection_limits() {
    for hex in ["#aAbB09", "#000000", "#FFFFFF"] {
        assert!(is_hex_color(hex), "{hex:?}");
    }
    for hex in [
        "aabbcc",
        "#abc",
        "#aabbccdd",
        "#12g456",
        " #aabbcc",
        "é12345",
    ] {
        assert!(!is_hex_color(hex), "{hex:?}");
    }
    assert!(can_add_color(0));
    assert!(can_add_color(MAX_3D_PRINT_COLORS - 1));
    assert!(!can_add_color(MAX_3D_PRINT_COLORS));
    assert!(!can_add_color(MAX_3D_PRINT_COLORS + 1));
}
