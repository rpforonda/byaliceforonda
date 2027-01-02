-- Gallery photos uploaded on the admin page. Public pictures, so not encrypted. The gallery's
-- order, titles and descriptions are JSON orders::api::GalleryPhoto in settings 'gallery'.
CREATE TABLE gallery_images (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  created_at   TEXT    NOT NULL,
  content_type TEXT    NOT NULL,                      -- image/jpeg | image/png | image/webp
  size         INTEGER NOT NULL,
  data         BLOB    NOT NULL                       -- at most orders::MAX_PROOF_BYTES
);
