//! Renders every page of the site to static HTML in `dist/` (run by scripts/build.sh).
//! The browser then hydrates the same markup with one of two hashed bundles: `pkg/app.*` for most
//! pages, `pkg/app-full.*` for the pages in `app::FULL_BUNDLE_PATHS` (admin, order status,
//! Cosmic Dash).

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

/// The built files a page links to, all under `/pkg/` with content-hashed names
/// (scripts/build.sh), so browsers may cache them for a year.
struct Assets {
    css: String,
    /// The bundle's JS glue, preloaded so it starts downloading with the page.
    js: String,
    /// The small module that starts that bundle.
    boot: String,
}

/// Starts hydration. A file rather than an inline script, so the Content-Security-Policy
/// (public/_headers) can allow scripts from this site only.
fn boot_js(js: &str, wasm: &str) -> String {
    format!(
        "import init, {{ hydrate }} from \"/{js}\";\ninit({{ module_or_path: \"/{wasm}\" }}).then(hydrate);\n"
    )
}

/// A short, stable name tag for `contents`. `DefaultHasher::new()` uses fixed keys, so the same
/// contents give the same tag on every build with this toolchain.
fn tag(contents: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    contents.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn page(meta: &PageMeta, body: &str, assets: &Assets) -> String {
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
<link rel="modulepreload" href="/{js}">
{head}</head>
<body class="bg-white text-gray-900 antialiased min-h-screen flex flex-col">{body}<script type="module" src="/{boot}"></script>
</body>
</html>
"#,
        css = assets.css,
        js = assets.js,
        boot = assets.boot,
        head = meta.head_html(),
    )
}

fn main() {
    let out = Path::new(std::env::args().nth(1).as_deref().unwrap_or("dist")).to_path_buf();
    // The built files' paths under `out`, content-hashed by the build script,
    // e.g. "pkg/app.3f2a1c9d0e4b.css".
    let arg = |n: usize, default: &str| std::env::args().nth(n).unwrap_or_else(|| default.into());
    let css = arg(2, "pkg/app.css");
    let write_boot = |js: String, wasm: &str| {
        let src = boot_js(&js, wasm);
        let boot = format!("pkg/boot.{}.js", tag(&src));
        fs::write(out.join(&boot), src).unwrap();
        Assets {
            css: css.clone(),
            js,
            boot,
        }
    };
    let lite = write_boot(arg(3, "pkg/app.js"), &arg(4, "pkg/app_bg.wasm"));
    let full = write_boot(arg(5, "pkg/app-full.js"), &arg(6, "pkg/app-full_bg.wasm"));
    let assets_for = |path: &str| {
        if app::FULL_BUNDLE_PATHS.contains(&path) {
            &full
        } else {
            &lite
        }
    };
    let mut indexable = Vec::new();
    for meta in routes() {
        let html = page(&meta, &render(meta.path), assets_for(meta.path));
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
        page(&not_found, &render("/404"), &lite),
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
