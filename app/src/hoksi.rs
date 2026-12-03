//! Hoksi Haus, the hand-painted banner studio at /hoksi-haus. Ported from `src/lib/hoksi/data.js`
//! and `src/lib/hoksi/gallery.js`. Banner sizes are [`orders::form::BannerSize`]; prices come
//! from the price list set on the admin page ([`crate::prices`]).

pub use orders::TURNAROUND_DAYS;
use orders::api::{PriceList, price_label};

/// Kept in two parts and joined only in the browser (`MailLink`), so the whole address never
/// appears in the prerendered HTML for bots to harvest.
pub const EMAIL_USER: &str = "hoksihaus";
pub const EMAIL_DOMAIN: &str = "gmail.com";

pub struct AddOn {
    pub label: &'static str,
    /// From the price list set on the admin page.
    pub price: fn(&PriceList) -> String,
}

pub const ADD_ONS: [AddOn; 2] = [
    AddOn {
        label: "rush order (1 week or less, if approved)",
        price: |p| format!("+{}", price_label(p.rush_fee_cents)),
    },
    AddOn {
        label: "detailed characters or borders",
        price: PriceList::detail_label,
    },
];

/// One work photo for the carousel, in `public/assets/hoksi/gallery/`.
pub struct Photo {
    pub file: &'static str,
    /// Not shown; labels the photo's button and full-size view for screen readers.
    pub title: &'static str,
    pub alt: &'static str,
    /// The file's pixel size (its shape sets the photo's width in the carousel).
    pub width: u32,
    pub height: u32,
}

impl Photo {
    pub fn src(&self) -> String {
        format!("/assets/hoksi/gallery/{}", self.file)
    }

    /// Width / height.
    pub fn ratio(&self) -> f64 {
        f64::from(self.width) / f64::from(self.height)
    }

    /// The popover's id, e.g. "banner-under-the-sea" for under-the-sea.jpg.
    pub fn id(&self) -> String {
        let stem = self
            .file
            .rsplit_once('.')
            .map_or(self.file, |(stem, _)| stem);
        format!("banner-{stem}")
    }
}

/// Work photos for the /hoksi-haus carousel, in display order.
///
/// To add one, put the photo in public/assets/hoksi/gallery/ (JPEG, PNG or WebP, about 1600px on
/// the long side, with its location data removed) and list it here with its pixel size, a short
/// title and a description for screen readers. Neither shows on the page. Keep the photos
/// family-friendly.
pub const GALLERY: &[Photo] = &[
    Photo {
        file: "under-the-sea.jpg",
        title: "Under the sea",
        alt: "A long kraft-paper banner with a mint-and-white striped border. It reads “Oneder the Sea” in white script and “Happy Birthday Dominic!” in blue, with a dolphin, a seal and a striped fish in party hats, plus shells, starfish and bubbles.",
        width: 1600,
        height: 1200,
    },
    Photo {
        file: "birthday-bunting.jpg",
        title: "Birthday bunting",
        alt: "A kraft-paper banner with a white grid pattern and a pale yellow center, strung with colorful bunting and stars. It reads “Happy Birthday” in multicolored letters and “Adrian + Tobi” in script, with a puppy holding a balloon.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "senior-sunrise.jpg",
        title: "Senior sunrise",
        alt: "A kraft-paper banner with a big orange half sun and its rays. It reads “senior sunrise” in white script and “SHS Class of 2027” on the sun, with colorful squiggles and stars.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-1.jpg",
        title: "Halloween birthday (1 of 5)",
        alt: "A tall kraft-paper banner hung on a wall, with an orange looped border, confetti and stars. It reads “Happy Birthday Archer”, with a bat, a ghost with mouse ears and a jack-o’-lantern shaped like a mouse head.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-2.jpg",
        title: "Halloween birthday (2 of 5)",
        alt: "The “Happy Birthday Archer” Halloween banner laid on a wooden floor, seen at an angle.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-3.jpg",
        title: "Halloween birthday (3 of 5)",
        alt: "The “Happy Birthday Archer” Halloween banner on a wooden floor, seen from a little further back.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-4.jpg",
        title: "Halloween birthday (4 of 5)",
        alt: "The “Happy Birthday Archer” Halloween banner on a wooden floor, held flat at its top corners.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-5.jpg",
        title: "Halloween birthday (5 of 5)",
        alt: "Close-up of the Halloween banner’s jack-o’-lantern: an orange pumpkin with mouse ears and a smiling yellow face, surrounded by confetti.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "ninja-academy-1.jpg",
        title: "Ninja training academy (1 of 3)",
        alt: "A kraft-paper banner with a row of red, yellow, blue and green toy bricks along the top and three ninja figures in red, blue and green. It reads “Ninjago Ninja Training Academy”.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "ninja-academy-2.jpg",
        title: "Ninja training academy (2 of 3)",
        alt: "The “Ninjago Ninja Training Academy” banner on a wooden floor, seen from the other end.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "ninja-academy-3.jpg",
        title: "Ninja training academy (3 of 3)",
        alt: "The “Ninjago Ninja Training Academy” banner laid diagonally on a wooden floor.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-1.jpg",
        title: "Painted football (1 of 6)",
        alt: "A hand-painted American football in brown and gold, held up against a white wall. It reads “Zane” in black on a gold panel and “class of 2027” in script.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-2.jpg",
        title: "Painted football (2 of 6)",
        alt: "The painted football turned to show a black panther’s head on gold and the letters “SHS”.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-3.jpg",
        title: "Painted football (3 of 6)",
        alt: "The painted football showing “class of 2027”, “SHS” on a gold panel and “#13”.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-4.jpg",
        title: "Painted football (4 of 6)",
        alt: "The painted football from the side, with “SHS”, “#13” and the edge of the panther.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-5.jpg",
        title: "Painted football (5 of 6)",
        alt: "The painted football held up against a white wall, showing “class of 2027”, “SHS” and “#13”.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-6.jpg",
        title: "Painted football (6 of 6)",
        alt: "The painted football tilted up and partly out of frame, showing the gold name panel and “of 2027” in script.",
        width: 900,
        height: 1600,
    },
];
