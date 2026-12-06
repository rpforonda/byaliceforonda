//! Shrinks a photo in the browser: longest side ≤ [`orders::PROOF_MAX_DIMENSION`], WebP where
//! the browser can encode it (JPEG otherwise), quality stepped down from 0.85 until it fits
//! [`orders::MAX_PROOF_BYTES`].

use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, CanvasRenderingContext2d, File, HtmlCanvasElement, ImageBitmap};

pub struct Shrunk {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub quality: f64,
    /// `image/webp`, or `image/jpeg` when the browser can't encode WebP.
    pub content_type: &'static str,
}

impl Shrunk {
    /// The format's short name, for messages.
    pub fn format(&self) -> &'static str {
        if self.content_type == WEBP {
            "WebP"
        } else {
            "JPEG"
        }
    }
}

const WEBP: &str = "image/webp";
const JPEG: &str = "image/jpeg";
const QUALITIES: [f64; 7] = [0.85, 0.78, 0.7, 0.62, 0.55, 0.47, 0.4];

pub async fn shrink(file: File) -> Result<Shrunk, String> {
    const UNREADABLE: &str = "This browser couldn't read that image. Try a JPEG or PNG.";
    let promise = window()
        .create_image_bitmap_with_blob(&file)
        .map_err(|_| UNREADABLE.to_string())?;
    let bitmap: ImageBitmap = JsFuture::from(promise)
        .await
        .ok()
        .and_then(|b| b.dyn_into().ok())
        .ok_or_else(|| UNREADABLE.to_string())?;
    let (w, h) = (bitmap.width().max(1), bitmap.height().max(1));
    let scale = (orders::PROOF_MAX_DIMENSION as f64 / w.max(h) as f64).min(1.0);
    let width = ((w as f64 * scale).round() as u32).max(1);
    let height = ((h as f64 * scale).round() as u32).max(1);

    const FAILED: &str = "Couldn't shrink the image in this browser.";
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .ok()
        .and_then(|c| c.dyn_into().ok())
        .ok_or_else(|| FAILED.to_string())?;
    canvas.set_width(width);
    canvas.set_height(height);
    let ctx: CanvasRenderingContext2d = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok())
        .ok_or_else(|| FAILED.to_string())?;
    ctx.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, 0.0, 0.0, width as f64, height as f64)
        .map_err(|_| FAILED.to_string())?;
    bitmap.close();

    // A browser that can't encode WebP hands back a PNG instead, so check what came out.
    let first = to_blob(&canvas, WEBP, QUALITIES[0])
        .await
        .ok_or_else(|| FAILED.to_string())?;
    let content_type = if first.type_() == WEBP {
        WEBP
    } else {
        // JPEG has no transparency: put PNG cut-outs on white, not black.
        ctx.set_global_composite_operation("destination-over")
            .map_err(|_| FAILED.to_string())?;
        ctx.set_fill_style_str("#ffffff");
        ctx.fill_rect(0.0, 0.0, width as f64, height as f64);
        JPEG
    };

    let mut last = None;
    for (i, quality) in QUALITIES.into_iter().enumerate() {
        let blob = if i == 0 && content_type == WEBP {
            first.clone()
        } else {
            to_blob(&canvas, content_type, quality)
                .await
                .ok_or_else(|| FAILED.to_string())?
        };
        let bytes = blob_bytes(&blob).await.ok_or_else(|| FAILED.to_string())?;
        let fits = bytes.len() <= orders::MAX_PROOF_BYTES;
        last = Some(Shrunk {
            bytes,
            width,
            height,
            quality,
            content_type,
        });
        if fits {
            break;
        }
    }
    // free the canvas memory now rather than at GC
    canvas.set_width(0);
    canvas.set_height(0);
    last.ok_or_else(|| FAILED.to_string())
}

async fn to_blob(canvas: &HtmlCanvasElement, content_type: &str, quality: f64) -> Option<Blob> {
    let canvas = canvas.clone();
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let done = Closure::once_into_js(move |blob: JsValue| {
            let _ = resolve.call1(&JsValue::NULL, &blob);
        });
        if canvas
            .to_blob_with_type_and_encoder_options(
                done.unchecked_ref(),
                content_type,
                &JsValue::from_f64(quality),
            )
            .is_err()
        {
            let _ = reject.call0(&JsValue::NULL);
        }
    });
    JsFuture::from(promise).await.ok()?.dyn_into::<Blob>().ok()
}

async fn blob_bytes(blob: &Blob) -> Option<Vec<u8>> {
    let buffer = JsFuture::from(blob.array_buffer()).await.ok()?;
    Some(js_sys::Uint8Array::new(&buffer).to_vec())
}
