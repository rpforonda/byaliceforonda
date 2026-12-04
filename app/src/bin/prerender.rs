//! Renders every page of the site to static HTML in `dist/` (run by scripts/build.sh).
//! The browser then hydrates the same markup with `pkg/app.js` + `pkg/app_bg.wasm`.

use app::{
    App, routes,
    seo::{PageMeta, SITE_URL},
};
use leptos::prelude::*;
use leptos_router::location::RequestUrl;
use std::{fs, path::Path};

fn render(path: &str) -> String {
    let owner = Owner::new();
    owner.with(|| {
        provide_context(RequestUrl::new(path));
        view! { <App /> }.to_html()
    })
}

/// Starts hydration. A file rather than an inline script, so the Content-Security-Policy
/// (public/_headers) can allow scripts from this site only.
const BOOT_JS: &str = "import init, { hydrate } from \"/pkg/app.js\";\ninit({ module_or_path: \"/pkg/app_bg.wasm\" }).then(hydrate);\n";

fn page(meta: &PageMeta, body: &str, css: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="icon" type="image/png" sizes="32x32" href="/favicon.png">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="stylesheet" href="/{css}">
<link rel="preload" href="/fonts/momo-signature/momo-signature-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="modulepreload" href="/pkg/app.js">
{head}</head>
<body class="bg-white text-gray-900 antialiased min-h-screen flex flex-col">{body}<script type="module" src="/boot.js"></script>
</body>
</html>
"#,
        head = meta.head_html(),
    )
}

fn main() {
    let out = Path::new(std::env::args().nth(1).as_deref().unwrap_or("dist")).to_path_buf();
    // the stylesheet's file name (content-hashed by the build script), e.g. "app.3f2a1c.css"
    let css = std::env::args().nth(2).unwrap_or_else(|| "app.css".into());
    fs::write(out.join("boot.js"), BOOT_JS).unwrap();
    let mut indexable = Vec::new();
    for meta in routes() {
        let html = page(&meta, &render(meta.path), &css);
        // /about -> about.html: Cloudflare's asset handling serves it at /about
        let file = if meta.path == "/" {
            "index.html".to_string()
        } else {
            format!("{}.html", &meta.path[1..])
        };
        let dest = out.join(&file);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, html).unwrap();
        println!("  {} -> {}", meta.path, file);
        if !meta.noindex {
            indexable.push(meta.path);
        }
    }
    let not_found = app::pages::not_found::meta();
    fs::write(
        out.join("404.html"),
        page(&not_found, &render("/404"), &css),
    )
    .unwrap();

    let urls: String = indexable
        .iter()
        .map(|p| format!("  <url>\n    <loc>{SITE_URL}{p}</loc>\n  </url>\n"))
        .collect();
    fs::write(
        out.join("sitemap.xml"),
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{urls}</urlset>\n"),
    )
    .unwrap();
}
