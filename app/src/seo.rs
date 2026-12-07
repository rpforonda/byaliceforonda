//! Site-wide SEO constants, per-page `<head>` metadata and structured data.

use serde_json::{Value, json};

pub const SITE_URL: &str = "https://catchupwithalice.com";
pub const SITE_NAME: &str = "Alice Foronda";

/// The book is sold on Amazon (paperback). The Shopify store is closed.
pub const AMAZON_URL: &str = "https://www.amazon.com/dp/B0HFTDNCKW";

pub struct OgImage {
    pub url: &'static str,
    pub width: u32,
    pub height: u32,
    pub alt: &'static str,
}

/// Social share image (1200×630), in public/ so its URL never changes.
pub const OG_IMAGE: OgImage = OgImage {
    url: "https://catchupwithalice.com/og-image.jpg",
    width: 1200,
    height: 630,
    alt: "Crosby the crocodile, Carla the capybara and Tank the turtle gazing up at a starry night sky",
};

/// Hoksi Haus's share image (1200×630): its logo on the Hoksi Haus cream, in public/ like
/// [`OG_IMAGE`].
pub const HOKSI_HAUS_OG_IMAGE: OgImage = OgImage {
    url: "https://catchupwithalice.com/hoksi-haus-og.png",
    width: 1200,
    height: 630,
    alt: "The Hoksi Haus logo",
};

/// One page's `<head>`: title, description, canonical path, share image and optional JSON-LD.
#[derive(Clone)]
pub struct PageMeta {
    pub path: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// The picture link previews show; [`OG_IMAGE`] unless the page sets its own.
    pub image: &'static OgImage,
    pub noindex: bool,
    pub json_ld: Option<Value>,
}

impl PageMeta {
    pub const fn new(path: &'static str, title: &'static str, description: &'static str) -> Self {
        Self {
            path,
            title,
            description,
            image: &OG_IMAGE,
            noindex: false,
            json_ld: None,
        }
    }

    /// Shows `image` in link previews instead of the site-wide [`OG_IMAGE`].
    pub fn image(mut self, image: &'static OgImage) -> Self {
        self.image = image;
        self
    }

    pub fn noindex(mut self) -> Self {
        self.noindex = true;
        self
    }

    pub fn json_ld(mut self, value: Value) -> Self {
        self.json_ld = Some(value);
        self
    }

    pub fn canonical(&self) -> String {
        format!("{SITE_URL}{}", self.path)
    }

    /// The page's `<head>` tags, as an HTML string for the prerenderer.
    pub fn head_html(&self) -> String {
        let t = esc(self.title);
        let d = esc(self.description);
        let c = esc(&self.canonical());
        let mut h = format!("<title>{t}</title>\n<meta name=\"description\" content=\"{d}\">\n");
        if self.noindex {
            h.push_str("<meta name=\"robots\" content=\"noindex, follow\">\n");
        } else {
            h.push_str(&format!("<link rel=\"canonical\" href=\"{c}\">\n"));
        }
        let og = self.image;
        h.push_str(&format!(
            "<meta property=\"og:site_name\" content=\"{SITE_NAME}\">\n\
             <meta property=\"og:type\" content=\"website\">\n\
             <meta property=\"og:locale\" content=\"en_US\">\n\
             <meta property=\"og:title\" content=\"{t}\">\n\
             <meta property=\"og:description\" content=\"{d}\">\n\
             <meta property=\"og:url\" content=\"{c}\">\n\
             <meta property=\"og:image\" content=\"{}\">\n\
             <meta property=\"og:image:width\" content=\"{}\">\n\
             <meta property=\"og:image:height\" content=\"{}\">\n\
             <meta property=\"og:image:alt\" content=\"{}\">\n\
             <meta name=\"twitter:card\" content=\"summary_large_image\">\n\
             <meta name=\"twitter:title\" content=\"{t}\">\n\
             <meta name=\"twitter:description\" content=\"{d}\">\n\
             <meta name=\"twitter:image\" content=\"{}\">\n\
             <meta name=\"twitter:image:alt\" content=\"{}\">\n",
            og.url,
            og.width,
            og.height,
            esc(og.alt),
            og.url,
            esc(og.alt)
        ));
        if let Some(ld) = &self.json_ld {
            // escape "<" so the content can't close the script tag
            let s = ld.to_string().replace('<', "\\u003c");
            h.push_str(&format!(
                "<script type=\"application/ld+json\">{s}</script>\n"
            ));
        }
        h
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Alice as a person. The description uses only facts already on the site (the about page).
pub fn author() -> Value {
    json!({
        "@type": "Person",
        "@id": format!("{SITE_URL}/#alice"),
        "name": "Alice J. Foronda",
        "alternateName": "Alice Foronda",
        "jobTitle": "Artist, author and content creator",
        "description": "Alice J. Foronda is a second-generation Korean American artist and content creator from Southern California, now living in Baden-Württemberg, Germany, and the author of the children's picture book Crosby's Cosmic Adventure.",
        "url": format!("{SITE_URL}/about"),
        "sameAs": ["https://instagram.com/byaliceforonda", "https://www.tiktok.com/@catchupwithalice"],
    })
}

pub fn book() -> Value {
    json!({
        "@type": "Book",
        "@id": format!("{SITE_URL}/book#book"),
        "name": "Crosby's Cosmic Adventure",
        "isbn": "9798995168706",
        "author": { "@id": format!("{SITE_URL}/#alice") },
        "illustrator": { "@type": "Person", "name": "Ponyo Nguyen" },
        "inLanguage": "en",
        "genre": "Children's picture book",
        "audience": { "@type": "PeopleAudience", "suggestedMinAge": 4, "suggestedMaxAge": 8 },
        "description": "Crosby the crocodile worries his tail's too thick and his claws too long. With a little courage and help from his friends Carla the capybara and Tank the turtle, he discovers just how brightly he can shine. A heartwarming story about bravery, belonging, and believing in yourself, for ages 4–8.",
        "image": OG_IMAGE.url,
        "url": format!("{SITE_URL}/book"),
        "workExample": { "@type": "Book", "bookFormat": "https://schema.org/Paperback", "url": AMAZON_URL },
    })
}

/// In the browser, keep `document.title` in step with client-side navigation (the prerendered
/// HTML already has the full `<head>` for the first page load).
pub fn use_title(meta: &PageMeta) {
    #[cfg(feature = "hydrate")]
    {
        leptos::prelude::document().set_title(meta.title);
    }
    #[cfg(not(feature = "hydrate"))]
    let _ = meta;
}
