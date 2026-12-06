//! The order form: fields, choices and validation. Field names and choices follow the Google
//! Form ("Banner Order Form") the site used before; 3D prints are new.

use serde::{Deserialize, Serialize};

use crate::MAX_3D_PRINT_COLORS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderKind {
    /// Hand-painted banner (poster).
    Banner,
    /// Hand-painted ball.
    PaintedBall,
    /// 3D print: an ornament or a custom piece in one of the [`PrintTier`] sizes, at most
    /// [`MAX_3D_PRINT_COLORS`] colours.
    Print3d,
    /// Artwork outside the usual offers (a photo backdrop, a sign): described in the design
    /// field, priced after the request.
    Custom,
}

impl OrderKind {
    pub const ALL: [OrderKind; 4] = [
        OrderKind::Banner,
        OrderKind::PaintedBall,
        OrderKind::Print3d,
        OrderKind::Custom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            OrderKind::Banner => "Painted banner",
            OrderKind::PaintedBall => "Painted ball",
            OrderKind::Print3d => "Custom 3D print",
            OrderKind::Custom => "Custom artwork",
        }
    }
}

/// Banner sizes. Their prices are in [`crate::api::PriceList`], set on the admin page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BannerSize {
    XS,
    S,
    M,
    L,
    XL,
}

impl BannerSize {
    pub const ALL: [BannerSize; 5] = [
        BannerSize::XS,
        BannerSize::S,
        BannerSize::M,
        BannerSize::L,
        BannerSize::XL,
    ];
    pub fn dimensions(self) -> &'static str {
        match self {
            BannerSize::XS => "85 × 65 cm",
            BannerSize::S => "85 × 75 cm",
            BannerSize::M => "85 × 100 cm",
            BannerSize::L => "85 × 150 cm",
            BannerSize::XL => "85 × 175 cm",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            BannerSize::XS => "XS",
            BannerSize::S => "S",
            BannerSize::M => "M",
            BannerSize::L => "L",
            BannerSize::XL => "XL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Occasion {
    Birthday,
    Graduation,
    /// "Holiday (New Years / Valentine's Day / Christmas / Fourth of July / Halloween / etc)"
    Holiday,
    Other,
}

impl Occasion {
    pub const ALL: [Occasion; 4] = [
        Occasion::Birthday,
        Occasion::Graduation,
        Occasion::Holiday,
        Occasion::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Occasion::Birthday => "Birthday",
            Occasion::Graduation => "Graduation",
            Occasion::Holiday => {
                "Holiday (New Year's, Valentine's Day, Christmas, Fourth of July, Halloween…)"
            }
            Occasion::Other => "Other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BallType {
    Volleyball,
    Football,
    Basketball,
    Other,
}

impl BallType {
    pub const ALL: [BallType; 4] = [
        BallType::Volleyball,
        BallType::Football,
        BallType::Basketball,
        BallType::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BallType::Volleyball => "Volleyball",
            BallType::Football => "Football",
            BallType::Basketball => "Basketball",
            BallType::Other => "Other (describe it below)",
        }
    }
}

/// What kind of 3D print, with its size and print-time limits. Custom pieces are quoted before
/// any work starts: print cost plus the tier's design fee (reorders skip the fee).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintTier {
    /// An ornament from a template.
    Ornament,
    Small,
    Medium,
    Large,
}

impl PrintTier {
    pub const ALL: [PrintTier; 4] = [
        PrintTier::Ornament,
        PrintTier::Small,
        PrintTier::Medium,
        PrintTier::Large,
    ];
    /// The three custom sizes (not the ornament), for the price table.
    pub const CUSTOM: [PrintTier; 3] = [PrintTier::Small, PrintTier::Medium, PrintTier::Large];
    pub fn label(self) -> &'static str {
        match self {
            PrintTier::Ornament => "Ornament",
            PrintTier::Small => "Small custom piece",
            PrintTier::Medium => "Medium custom piece",
            PrintTier::Large => "Large custom piece",
        }
    }
    /// Largest piece, width × depth × height.
    pub fn max_size(self) -> &'static str {
        match self {
            PrintTier::Ornament => "the template's size",
            PrintTier::Small => "6 × 6 × 4 cm",
            PrintTier::Medium => "12 × 12 × 12 cm",
            PrintTier::Large => "20 × 20 × 20 cm",
        }
    }
    /// "small", "medium", "large" or "ornament".
    pub fn size_word(self) -> &'static str {
        match self {
            PrintTier::Ornament => "ornament",
            PrintTier::Small => "small",
            PrintTier::Medium => "medium",
            PrintTier::Large => "large",
        }
    }

    /// The tier an order was placed with, from its stored size text ("Medium custom piece: …").
    /// `None` for orders from before the tiers.
    pub fn from_print_size(text: &str) -> Option<PrintTier> {
        PrintTier::ALL.into_iter().find(|t| {
            text.strip_prefix(t.label())
                .is_some_and(|rest| rest.starts_with(':'))
        })
    }

    /// Longest print time for one piece.
    pub fn max_hours(self) -> u32 {
        match self {
            PrintTier::Ornament | PrintTier::Small => 2,
            PrintTier::Medium => 6,
            PrintTier::Large => 12,
        }
    }
    /// One-off design fee for a custom piece, in euros ("from" for large). None for ornaments.
    /// "€20", or "from €90" for the large size (its design work varies most); `None` for
    /// ornaments. From the price list set on the admin page.
    pub fn design_fee(self, prices: &crate::api::PriceList) -> Option<String> {
        let i = PrintTier::CUSTOM.iter().position(|t| *t == self)?;
        let fee = crate::api::price_label(prices.design_fee_cents[i]);
        Some(if self == PrintTier::Large {
            format!("from {fee}")
        } else {
            fee
        })
    }
    /// One line for the form and the admin page.
    pub fn summary(self, prices: &crate::api::PriceList) -> String {
        match self {
            PrintTier::Ornament => match prices.ornament_from_cents {
                Some(c) => format!(
                    "Made from a Hoksi Haus template, from {}",
                    crate::api::price_label(c)
                ),
                None => "Made from a Hoksi Haus template".to_owned(),
            },
            t => format!(
                "Up to {}, at most {} hours of printing. Design fee {}",
                t.max_size(),
                t.max_hours(),
                t.design_fee(prices).unwrap_or_default()
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    PickUp,
    Delivery,
}

impl Delivery {
    pub const ALL: [Delivery; 2] = [Delivery::PickUp, Delivery::Delivery];
    pub fn label(self) -> &'static str {
        match self {
            Delivery::PickUp => "Pick up",
            Delivery::Delivery => "Delivery (we'll confirm if it's possible)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Payment {
    /// "IBAN Transfer 24 hours before"
    IbanTransfer,
    /// "Cash at delivery"
    Cash,
}

impl Payment {
    pub const ALL: [Payment; 2] = [Payment::IbanTransfer, Payment::Cash];
    pub fn label(self) -> &'static str {
        match self {
            Payment::IbanTransfer => "IBAN transfer, 24 hours before",
            Payment::Cash => "Cash at pick-up or delivery",
        }
    }
}

/// Everything the order form sends. Personal fields (name, email, phone, address, design
/// notes) are encrypted by the Worker before they're stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OrderRequest {
    pub kind: Option<OrderKind>,
    pub name: String,
    pub email: String,
    /// Optional; only for delivery questions.
    pub phone: String,
    /// Required for delivery, ignored for pick-up.
    pub address: String,
    /// YYYY-MM-DD
    pub needed_by: String,
    pub occasion: Option<Occasion>,
    /// Banner only.
    pub banner_size: Option<BannerSize>,
    /// Painted ball only.
    pub ball_type: Option<BallType>,
    /// Painted ball only: should the studio buy the ball?
    pub buy_ball: bool,
    /// 3D print only: the filament type, e.g. "PETG", from the studio's
    /// [`crate::filament::FilamentList`]. Empty while the studio lists no filaments.
    pub print_material: String,
    /// 3D print only: one entry per colour, at most [`MAX_3D_PRINT_COLORS`].
    pub print_colors: Vec<String>,
    /// 3D print only: ornament or a custom size. The Worker stores it as the order's print size.
    pub print_tier: Option<PrintTier>,
    /// 3D print only: free-text size. No longer asked on the form; kept so older clients and
    /// orders still work.
    pub print_size: String,
    /// Themes, colours, characters, wording: what to make.
    pub design: String,
    /// Needed in less than a week (a €15 rush fee applies if the request is approved).
    pub rush: bool,
    pub delivery: Option<Delivery>,
    pub payment: Option<Payment>,
    /// May Hoksi Haus photograph the finished piece or event setup and share the photos?
    pub photo_permission: Option<bool>,
    /// Hidden field real visitors never fill in; bots do.
    pub website: String,
    /// Cloudflare Turnstile response token.
    pub turnstile_token: String,
}

/// One problem with a submitted form, keyed by field so the form can show it in place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl FieldError {
    pub fn new(field: &str, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

const MAX_SHORT: usize = 200;
const MAX_LONG: usize = 4000;

/// A very small email check: something@something.something, no spaces and none of the
/// characters that could change a mailto: link or a mail header. The real check is whether
/// the studio's reply arrives.
pub fn looks_like_email(s: &str) -> bool {
    let s = s.trim();
    let Some((user, domain)) = s.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !s.chars().any(char::is_whitespace)
        // these would add recipients or text to the admin page's mailto: links
        && !s.contains(['?', '&', '#', '%', '<', '>', ',', ';', '"', '\\'])
        && !s.chars().any(char::is_control)
        && s.matches('@').count() == 1
        && s.len() <= 254
}

/// YYYY-MM-DD with a plausible month and day.
pub fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut parts = s.trim().splitn(3, '-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    ((2000..=2100).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days[(m - 1) as usize])
        .then_some((y, m, d))
}

impl OrderRequest {
    /// Checks every rule and returns all problems at once. `today` (YYYY-MM-DD) rejects dates in
    /// the past; pass `None` to skip that check.
    pub fn validate(&self, today: Option<&str>) -> Result<(), Vec<FieldError>> {
        let mut e = Vec::new();
        let req = |e: &mut Vec<FieldError>, field: &str, v: &str, what: &str| {
            if v.trim().is_empty() {
                e.push(FieldError::new(field, format!("Please enter {what}.")));
            } else if v.chars().count() > MAX_SHORT {
                e.push(FieldError::new(
                    field,
                    format!("Please keep this under {MAX_SHORT} characters."),
                ));
            }
        };
        req(&mut e, "name", &self.name, "your name");
        if self.email.trim().is_empty() {
            e.push(FieldError::new("email", "Please enter your email address."));
        } else if !looks_like_email(&self.email) {
            e.push(FieldError::new("email", "Please check your email address."));
        }
        if self.phone.chars().count() > 40 {
            e.push(FieldError::new("phone", "Please check your phone number."));
        }
        match parse_date(&self.needed_by) {
            None => e.push(FieldError::new(
                "needed_by",
                "Please choose the date you need it by.",
            )),
            Some(_) => {
                if let Some(today) = today
                    && self.needed_by.trim() < today
                {
                    e.push(FieldError::new(
                        "needed_by",
                        "Please choose a date that isn't in the past.",
                    ));
                }
            }
        }
        if self.occasion.is_none() {
            e.push(FieldError::new(
                "occasion",
                "Please choose what you're celebrating.",
            ));
        }
        if self.design.trim().is_empty() {
            e.push(FieldError::new(
                "design",
                "Please describe what you'd like.",
            ));
        } else if self.design.chars().count() > MAX_LONG {
            e.push(FieldError::new(
                "design",
                format!("Please keep this under {MAX_LONG} characters."),
            ));
        }
        match self.kind {
            None => e.push(FieldError::new(
                "kind",
                "Please choose what you'd like to order.",
            )),
            // Everything is in the description.
            Some(OrderKind::Custom) => {}
            Some(OrderKind::Banner) => {
                if self.banner_size.is_none() {
                    e.push(FieldError::new(
                        "banner_size",
                        "Please choose a banner size.",
                    ));
                }
            }
            Some(OrderKind::PaintedBall) => {
                if self.ball_type.is_none() {
                    e.push(FieldError::new(
                        "ball_type",
                        "Please choose the kind of ball.",
                    ));
                }
            }
            Some(OrderKind::Print3d) => {
                if self.print_tier.is_none() {
                    e.push(FieldError::new(
                        "print_tier",
                        "Please choose an ornament or a size.",
                    ));
                }
                let colors: Vec<&str> = self
                    .print_colors
                    .iter()
                    .map(|c| c.trim())
                    .filter(|c| !c.is_empty())
                    .collect();
                if colors.is_empty() {
                    e.push(FieldError::new(
                        "print_colors",
                        "Please name at least one colour.",
                    ));
                } else if colors.len() > MAX_3D_PRINT_COLORS {
                    e.push(FieldError::new(
                        "print_colors",
                        format!(
                            "3D prints can have at most {MAX_3D_PRINT_COLORS} colours for now."
                        ),
                    ));
                } else if colors.iter().any(|c| c.chars().count() > 40) {
                    e.push(FieldError::new(
                        "print_colors",
                        "Please keep each colour name short.",
                    ));
                }
                if self.print_material.chars().count() > crate::filament::MAX_FILAMENT_NAME {
                    e.push(FieldError::new(
                        "print_material",
                        "Please choose one of the filaments listed.",
                    ));
                }
                if self.print_size.chars().count() > MAX_SHORT {
                    e.push(FieldError::new(
                        "print_size",
                        format!("Please keep this under {MAX_SHORT} characters."),
                    ));
                }
            }
        }
        match self.delivery {
            None => e.push(FieldError::new(
                "delivery",
                "Please choose pick-up or delivery.",
            )),
            Some(Delivery::Delivery) => {
                req(&mut e, "address", &self.address, "the delivery address")
            }
            Some(Delivery::PickUp) => {}
        }
        if self.address.chars().count() > 500 {
            e.push(FieldError::new(
                "address",
                "Please keep the address under 500 characters.",
            ));
        }
        if self.payment.is_none() {
            e.push(FieldError::new(
                "payment",
                "Please choose how you'd like to pay.",
            ));
        }
        if self.photo_permission.is_none() {
            e.push(FieldError::new(
                "photo_permission",
                "Please answer yes or no.",
            ));
        }
        if e.is_empty() { Ok(()) } else { Err(e) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn valid_banner() -> OrderRequest {
        OrderRequest {
            kind: Some(OrderKind::Banner),
            name: "Sam".into(),
            email: "sam@example.com".into(),
            needed_by: "2027-01-20".into(),
            occasion: Some(Occasion::Birthday),
            banner_size: Some(BannerSize::M),
            design: "Dinosaurs, green and orange".into(),
            delivery: Some(Delivery::PickUp),
            payment: Some(Payment::Cash),
            photo_permission: Some(false),
            ..Default::default()
        }
    }

    fn fields(r: &OrderRequest) -> Vec<String> {
        r.validate(Some("2026-12-02"))
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.field)
            .collect()
    }

    #[test]
    fn valid_banner_passes() {
        assert_eq!(valid_banner().validate(Some("2026-12-02")), Ok(()));
    }

    #[test]
    fn empty_form_lists_every_required_field() {
        let f = fields(&OrderRequest::default());
        for want in [
            "name",
            "email",
            "needed_by",
            "occasion",
            "design",
            "kind",
            "delivery",
            "payment",
        ] {
            assert!(f.contains(&want.to_string()), "missing {want} in {f:?}");
        }
    }

    #[test]
    fn print3d_colour_limit_is_enforced() {
        let mut r = valid_banner();
        r.kind = Some(OrderKind::Print3d);
        r.print_colors = vec!["red".into(), "white".into()];
        assert_eq!(fields(&r), vec!["print_tier"]);
        r.print_tier = Some(PrintTier::Medium);
        assert_eq!(r.validate(None), Ok(()));
        r.print_colors.push("blue".into());
        assert_eq!(fields(&r), vec!["print_colors"]);
        // blank entries don't count as colours
        r.print_colors = vec!["red".into(), " ".into(), "".into()];
        assert_eq!(r.validate(None), Ok(()));
        r.print_colors.clear();
        assert_eq!(fields(&r), vec!["print_colors"]);
    }

    #[test]
    fn colour_limit_follows_the_constant() {
        let mut r = valid_banner();
        r.kind = Some(OrderKind::Print3d);
        r.print_tier = Some(PrintTier::Ornament);
        r.print_colors = (0..MAX_3D_PRINT_COLORS).map(|i| format!("c{i}")).collect();
        assert_eq!(r.validate(None), Ok(()));
        r.print_colors.push("one too many".into());
        assert!(r.validate(None).is_err());
    }

    #[test]
    fn ball_needs_a_type_and_banner_a_size() {
        let mut r = valid_banner();
        r.banner_size = None;
        assert_eq!(fields(&r), vec!["banner_size"]);
        r.kind = Some(OrderKind::PaintedBall);
        assert_eq!(fields(&r), vec!["ball_type"]);
        r.ball_type = Some(BallType::Volleyball);
        assert_eq!(r.validate(None), Ok(()));
    }

    #[test]
    fn delivery_needs_an_address() {
        let mut r = valid_banner();
        r.delivery = Some(Delivery::Delivery);
        assert_eq!(fields(&r), vec!["address"]);
        r.address = "Hauptstr. 1, Stuttgart".into();
        assert_eq!(r.validate(None), Ok(()));
    }

    #[test]
    fn dates_and_emails() {
        let mut r = valid_banner();
        r.needed_by = "2026-11-30".into();
        assert_eq!(fields(&r), vec!["needed_by"]);
        r.needed_by = "2027-02-30".into();
        assert_eq!(fields(&r), vec!["needed_by"]);
        r.needed_by = "2027-02-28".into();
        for bad in ["sam", "sam@", "@x.de", "sam@x", "s m@x.de", "a@b@c.de"] {
            r.email = bad.into();
            assert_eq!(fields(&r), vec!["email"], "{bad}");
        }
    }
}
