//! Hoksi Haus, the hand-painted banner studio at /hoksi-haus. Ported from `src/lib/hoksi/data.js`
//! and `src/lib/hoksi/gallery.js`. Banner sizes are [`orders::form::BannerSize`]; prices come
//! from the price list set on the admin page ([`crate::prices`]).

use leptos::prelude::*;
pub use orders::TURNAROUND_DAYS;
use orders::api::{GalleryPhoto, PriceList, price_label};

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

/// One built-in work photo, in `public/assets/hoksi/gallery/`.
struct Photo {
    file: &'static str,
    /// Not shown; labels the photo's button and full-size view for screen readers.
    title: &'static str,
    alt: &'static str,
    /// The file's pixel size (its shape sets the photo's width in the carousel).
    width: u32,
    height: u32,
}

impl Photo {
    fn to_gallery_photo(&self) -> GalleryPhoto {
        GalleryPhoto {
            src: format!("{SITE_GALLERY}{}", self.file),
            title: self.title.to_string(),
            alt: self.alt.to_string(),
            width: self.width,
            height: self.height,
        }
    }
}

/// The photos that ship with the site, shown until an admin saves a gallery.
pub fn default_gallery() -> Vec<GalleryPhoto> {
    GALLERY.iter().map(Photo::to_gallery_photo).collect()
}

/// Where to load a gallery photo from. A gallery saved before the built-in photos shipped as
/// WebP names their `.jpg` files; each has a much smaller `.webp` beside it, so load that.
pub fn photo_src(p: &GalleryPhoto) -> String {
    match p
        .src
        .strip_prefix(SITE_GALLERY)
        .and_then(|name| name.strip_suffix(".jpg"))
    {
        Some(stem) => format!("{SITE_GALLERY}{stem}.webp"),
        None => p.src.clone(),
    }
}

/// Where the built-in work photos are served from.
const SITE_GALLERY: &str = "/assets/hoksi/gallery/";

/// Width / height.
pub fn photo_ratio(p: &GalleryPhoto) -> f64 {
    f64::from(p.width.max(1)) / f64::from(p.height.max(1))
}

/// The full-size popover's id, from the photo's file name: "banner-under-the-sea-photo" for
/// `.../under-the-sea-photo.jpg`, "banner-12" for the upload `/api/gallery/12`.
pub fn photo_id(p: &GalleryPhoto) -> String {
    let name = p.src.rsplit('/').next().unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let slug: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("banner-{slug}")
}

#[derive(Clone, Copy)]
struct Gallery(RwSignal<Vec<GalleryPhoto>>);

/// The gallery for this page: the built-in photos in the prerendered HTML and the first browser
/// render (so they match), then the list saved on the admin page, if there is one. Shared through
/// context like [`crate::prices::use_prices`].
pub fn use_gallery() -> RwSignal<Vec<GalleryPhoto>> {
    if let Some(Gallery(g)) = use_context::<Gallery>() {
        return g;
    }
    let g = RwSignal::new(default_gallery());
    provide_context(Gallery(g));
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            // null: never saved, keep the built-in photos
            if let Ok(r) = gloo_net::http::Request::get("/api/gallery").send().await
                && r.ok()
                && let Ok(Some(list)) = r.json::<Option<Vec<GalleryPhoto>>>().await
                && g.try_with_untracked(|cur| *cur != list) == Some(true)
            {
                g.try_set(list);
            }
        });
    });
    g
}

/// Work photos for the /hoksi-haus carousel, in display order.
///
/// The admin page's gallery manager replaces this list once it's saved there (uploads and
/// order). To change the built-in list instead, put the photo in public/assets/hoksi/gallery/
/// (JPEG, PNG or WebP, about 1600px on the long side, with its location data removed) and list it
/// here with its pixel size, a short title and a description for screen readers. Neither shows on
/// the page. Keep the photos family-friendly.
const GALLERY: &[Photo] = &[
    Photo {
        file: "under-the-sea-photo.webp",
        title: "Under the sea",
        alt: "A long kraft-paper banner with a mint-and-white striped border. It reads “Oneder the Sea” in white script and “Happy Birthday Dominic!” in blue, with a dolphin, a seal and a striped fish in party hats, plus shells, starfish and bubbles.",
        width: 1600,
        height: 1200,
    },
    Photo {
        file: "birthday-bunting-photo.webp",
        title: "Birthday bunting",
        alt: "A kraft-paper banner with a white grid pattern and a pale yellow center, strung with colorful bunting and stars. It reads “Happy Birthday” in multicolored letters and “Adrian + Tobi” in script, with a puppy holding a balloon.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "senior-sunrise-photo.webp",
        title: "Senior sunrise",
        alt: "A kraft-paper banner with a big orange half sun and its rays. It reads “senior sunrise” in white script and “SHS Class of 2027” on the sun, with colorful squiggles and stars.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "halloween-birthday-1.webp",
        title: "Halloween birthday",
        alt: "A tall kraft-paper banner with an orange looped border, confetti and stars. It reads “Happy Birthday Archer”, with a bat, a ghost with mouse ears and a jack-o’-lantern shaped like a mouse head.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "ninja-academy-3.webp",
        title: "Ninja training academy",
        alt: "A kraft-paper banner with a row of red, yellow, blue and green toy bricks along the top and three ninja figures in red, blue and green. It reads “Ninjago Ninja Training Academy”.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-1.webp",
        title: "Painted football (1 of 2)",
        alt: "A hand-painted American football in brown and gold, held up in one hand. It reads “Zane” in black on a gold panel and “class of 2027” in script.",
        width: 1200,
        height: 1600,
    },
    Photo {
        file: "painted-football-2.webp",
        title: "Painted football (2 of 2)",
        alt: "The painted football, held up in one hand and turned to show a black panther’s head on gold and the letters “SHS”.",
        width: 1200,
        height: 1600,
    },
];
