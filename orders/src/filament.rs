//! The studio's filaments: each type (PLA, PETG, TPU…) with the colours on hand. Edited on the
//! admin page, read by the order form from `/api/filaments`, and checked by the Worker when a 3D
//! print order comes in.
//!
//! While no colour is in stock (nothing saved yet), the form falls back to free-text colours and
//! asks for no filament type, so 3D orders keep working.

use crate::MAX_3D_PRINT_COLORS;
use crate::form::FieldError;
use serde::{Deserialize, Serialize};

/// Most filament types the list holds.
pub const MAX_FILAMENT_TYPES: usize = 12;
/// Most colours one filament type holds.
pub const MAX_COLORS_PER_TYPE: usize = 60;
/// Longest filament type or colour name, in characters.
pub const MAX_FILAMENT_NAME: usize = 40;

/// The filament types, in the order the form lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilamentList {
    pub types: Vec<FilamentType>,
}

/// One filament type and its colours.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilamentType {
    /// e.g. "PETG"
    pub name: String,
    pub colors: Vec<FilamentColor>,
}

/// One colour of a filament type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilamentColor {
    /// e.g. "Galaxy Black"
    pub name: String,
    /// The swatch shown on the form, "#rrggbb".
    pub hex: String,
    /// Out-of-stock colours stay on the admin list but leave the form.
    pub in_stock: bool,
}

/// Whether `hex` is a colour like "#1a2b3c".
pub fn is_hex_color(hex: &str) -> bool {
    hex.len() == 7 && hex.starts_with('#') && hex[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Whether a name is filled in and short enough.
fn name_ok(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= MAX_FILAMENT_NAME
}

/// Names compared the way a person would: trimmed, ignoring case.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl FilamentType {
    /// The colour with this name, in stock or not.
    pub fn color(&self, name: &str) -> Option<&FilamentColor> {
        self.colors.iter().find(|c| same_name(&c.name, name))
    }
}

impl FilamentList {
    /// What's wrong with the list, for the admin page; empty when it can be saved.
    pub fn validate(&self) -> Vec<String> {
        let mut e = Vec::new();
        if self.types.len() > MAX_FILAMENT_TYPES {
            e.push(format!(
                "Keep it to {MAX_FILAMENT_TYPES} filament types or fewer."
            ));
        }
        for (i, t) in self.types.iter().enumerate() {
            let label = if t.name.trim().is_empty() {
                format!("Filament type {}", i + 1)
            } else {
                t.name.trim().to_string()
            };
            if !name_ok(&t.name) {
                e.push(format!(
                    "{label}: give it a name of up to {MAX_FILAMENT_NAME} characters."
                ));
            }
            if self.types[..i].iter().any(|o| same_name(&o.name, &t.name)) {
                e.push(format!("{label} is listed twice."));
            }
            if t.colors.len() > MAX_COLORS_PER_TYPE {
                e.push(format!(
                    "{label}: keep it to {MAX_COLORS_PER_TYPE} colours or fewer."
                ));
            }
            for (j, c) in t.colors.iter().enumerate() {
                if !name_ok(&c.name) {
                    e.push(format!(
                        "{label}, colour {}: give it a name of up to {MAX_FILAMENT_NAME} characters.",
                        j + 1
                    ));
                } else if t.colors[..j].iter().any(|o| same_name(&o.name, &c.name)) {
                    e.push(format!("{label}: {} is listed twice.", c.name.trim()));
                }
                if !is_hex_color(&c.hex) {
                    e.push(format!("{label}, colour {}: pick a swatch colour.", j + 1));
                }
            }
        }
        e
    }

    /// The list with names trimmed and hex in lower case, as it's saved.
    pub fn tidy(mut self) -> Self {
        for t in &mut self.types {
            t.name = t.name.trim().to_string();
            for c in &mut t.colors {
                c.name = c.name.trim().to_string();
                c.hex = c.hex.to_ascii_lowercase();
            }
        }
        self
    }

    /// What the order form sees: only colours in stock, and only types that have one.
    pub fn public(&self) -> Self {
        FilamentList {
            types: self
                .types
                .iter()
                .filter_map(|t| {
                    let colors: Vec<FilamentColor> =
                        t.colors.iter().filter(|c| c.in_stock).cloned().collect();
                    (!colors.is_empty()).then(|| FilamentType {
                        name: t.name.clone(),
                        colors,
                    })
                })
                .collect(),
        }
    }

    /// Whether the form offers a choice of filament (any colour is in stock). If not, it asks
    /// for colours in words.
    pub fn offered(&self) -> bool {
        self.types
            .iter()
            .any(|t| t.colors.iter().any(|c| c.in_stock))
    }

    /// The type with this name, if any.
    pub fn find(&self, name: &str) -> Option<&FilamentType> {
        self.types.iter().find(|t| same_name(&t.name, name))
    }

    /// Checks a 3D print order's filament and colours against what's in stock. `colors` are the
    /// order's colours with blanks removed (the form's own checks cover how many). When nothing
    /// is in stock, any filament and colours are taken, as before the list existed.
    pub fn check_choice(&self, material: &str, colors: &[String]) -> Vec<FieldError> {
        if !self.offered() {
            return Vec::new();
        }
        let Some(t) = self
            .find(material)
            .filter(|t| t.colors.iter().any(|c| c.in_stock))
        else {
            return vec![FieldError::new(
                "print_material",
                "Please choose one of the filaments listed.",
            )];
        };
        let mut e = Vec::new();
        let in_stock = |name: &str| t.color(name).is_some_and(|c| c.in_stock);
        if colors.iter().any(|c| !in_stock(c)) {
            e.push(FieldError::new(
                "print_colors",
                format!("Please choose colours listed for {}.", t.name),
            ));
        } else if colors
            .iter()
            .enumerate()
            .any(|(i, c)| colors[..i].iter().any(|o| same_name(o, c)))
        {
            e.push(FieldError::new(
                "print_colors",
                "Please choose each colour once.",
            ));
        }
        e
    }
}

/// Whether one more colour can be ticked, given how many are ticked.
pub fn can_add_color(ticked: usize) -> bool {
    ticked < MAX_3D_PRINT_COLORS
}
