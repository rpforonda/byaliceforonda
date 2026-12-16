//! The Hoksi Haus work-photo gallery: serving photos and the admin's uploads and saves.

use super::*;

const DRAFT_GALLERY_IMAGE_PREFIX: &str = "/api/admin/gallery/images/";
const PUBLIC_GALLERY_IMAGE_PREFIX: &str = "/api/gallery/";

fn gallery_id(src: &str, prefix: &str) -> Option<i64> {
    let id = src.strip_prefix(prefix)?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// The id in `/api/gallery/{id}`.
pub(super) fn gallery_image_id(src: &str) -> Option<i64> {
    gallery_id(src, PUBLIC_GALLERY_IMAGE_PREFIX)
}

fn draft_gallery_image_id(src: &str) -> Option<i64> {
    gallery_id(src, DRAFT_GALLERY_IMAGE_PREFIX)
}

async fn stored_gallery_image(ctx: &Ctx<'_>, id: i64) -> R<(String, Vec<u8>)> {
    ctx.store
        .gallery_image(id)
        .await
        .map_err(store_err)?
        .ok_or_else(|| error(404, "No such photo."))
}

/// A photo that ships with the site: `/assets/hoksi/gallery/` and a plain file name.
pub(super) fn is_site_gallery_photo(src: &str) -> bool {
    let Some(name) = src.strip_prefix("/assets/hoksi/gallery/") else {
        return false;
    };
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && matches!(ext, "jpg" | "jpeg" | "png" | "webp")
}

pub(super) async fn gallery_image(ctx: &Ctx<'_>, id: &str) -> R<ApiResponse> {
    let not_found = || error(404, "No such photo.");
    let src = format!("{PUBLIC_GALLERY_IMAGE_PREFIX}{id}");
    let id = gallery_image_id(&src).ok_or_else(not_found)?;
    let published = ctx
        .gallery()
        .await?
        .is_some_and(|photos| photos.iter().any(|photo| photo.src == src));
    if !published {
        return Err(not_found());
    }
    let (content_type, data) = stored_gallery_image(ctx, id).await?;
    Ok(public_image(&content_type, data))
}

/// An uploaded image preview, available only through the authenticated admin API.
pub(super) async fn admin_gallery_image(ctx: &Ctx<'_>, id: &str) -> R<ApiResponse> {
    let src = format!("{DRAFT_GALLERY_IMAGE_PREFIX}{id}");
    let id = draft_gallery_image_id(&src).ok_or_else(|| error(404, "No such photo."))?;
    let (content_type, data) = stored_gallery_image(ctx, id).await?;
    Ok(image(&content_type, data))
}

pub(super) async fn admin_upload_gallery_image(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    use base64::Engine as _;
    if req.body.len() > MAX_PROOF_UPLOAD_BYTES {
        return Err(error(413, "The image is too large."));
    }
    let up: GalleryUpload = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    let declared = up.content_type.trim().to_ascii_lowercase();
    let data = base64::engine::general_purpose::STANDARD
        .decode(up.data.trim())
        .map_err(|_| error(400, "We couldn't read the image."))?;
    if data.len() > orders::MAX_PROOF_BYTES {
        return Err(error(
            413,
            &format!(
                "Gallery photos can be at most {:.1} MB. Please shrink it (the admin page does this automatically).",
                orders::MAX_PROOF_BYTES as f64 / 1_000_000.0
            ),
        ));
    }
    if data.is_empty() || sniff_image(&data) != Some(declared.as_str()) {
        return Err(error(400, "The file isn't a JPEG, PNG or WebP image."));
    }
    let id = ctx
        .store
        .insert_gallery_image(&ctx.now(), &declared, &data)
        .await
        .map_err(store_err)?;
    Ok(json(
        201,
        &GalleryImageCreated {
            src: format!("{DRAFT_GALLERY_IMAGE_PREFIX}{id}"),
        },
    ))
}

/// Saves the whole gallery (order, titles, descriptions) and deletes uploaded images it no
/// longer lists.
pub(super) async fn admin_save_gallery(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    // Not parse_json: 40 photos with long descriptions can pass its cap for small forms.
    if req.body.len() > 128 * 1024 {
        return Err(error(413, "The request is too large."));
    }
    let mut photos: Vec<GalleryPhoto> = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    if photos.len() > MAX_GALLERY_PHOTOS {
        return Err(error(
            400,
            &format!("The gallery can hold at most {MAX_GALLERY_PHOTOS} photos."),
        ));
    }
    let stored = ctx.store.gallery_image_ids().await.map_err(store_err)?;
    let mut problems = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut kept = std::collections::HashSet::new();
    for (i, p) in photos.iter_mut().enumerate() {
        let n = i + 1;
        problems.extend(p.problems(n));
        let uploaded_id = draft_gallery_image_id(&p.src).or_else(|| gallery_image_id(&p.src));
        if let Some(id) = uploaded_id {
            p.src = format!("{PUBLIC_GALLERY_IMAGE_PREFIX}{id}");
        }
        if !seen.insert(p.src.clone()) {
            problems.push(format!("Photo {n} is in the gallery twice."));
        }
        match uploaded_id {
            Some(id) if stored.contains(&id) => {
                kept.insert(id);
            }
            Some(_) => problems.push(format!("Photo {n}: that upload is gone. Upload it again.")),
            None if is_site_gallery_photo(&p.src) => {}
            None => problems.push(format!("Photo {n}: unknown photo.")),
        }
    }
    if !problems.is_empty() {
        return Err(error(400, &problems.join(" ")));
    }
    let photos: Vec<GalleryPhoto> = photos
        .into_iter()
        .map(|p| GalleryPhoto {
            title: p.title.trim().to_string(),
            alt: p.alt.trim().to_string(),
            ..p
        })
        .collect();
    let v = serde_json::to_string(&photos).map_err(|e| internal("json", e))?;
    ctx.store
        .set_setting(GALLERY_KEY, &v, &ctx.now())
        .await
        .map_err(store_err)?;
    for id in stored.into_iter().filter(|id| !kept.contains(id)) {
        ctx.store
            .delete_gallery_image(id)
            .await
            .map_err(store_err)?;
    }
    Ok(json(200, &photos))
}
