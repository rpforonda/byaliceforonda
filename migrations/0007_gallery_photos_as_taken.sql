-- The site's banner and football photos are now shown as taken (feet covered by the floor or
-- grass where they showed), not cropped. A gallery saved on the admin page still names the old
-- cropped files, so point it at the new ones with their sizes. Uploads and anything else in the
-- saved list stay as they are; with no saved gallery this changes nothing.
UPDATE settings
SET value =
  replace(replace(replace(replace(replace(replace(
  replace(replace(replace(replace(replace(replace(
  replace(replace(value,
    '"/assets/hoksi/gallery/under-the-sea-full.jpg"', '"/assets/hoksi/gallery/under-the-sea-photo.jpg"'),
    '"/assets/hoksi/gallery/birthday-bunting-full.jpg"', '"/assets/hoksi/gallery/birthday-bunting-photo.jpg"'),
    '"/assets/hoksi/gallery/senior-sunrise-full.jpg"', '"/assets/hoksi/gallery/senior-sunrise-photo.jpg"'),
    '"/assets/hoksi/gallery/ninja-academy-3-full.jpg"', '"/assets/hoksi/gallery/ninja-academy-3.jpg"'),
    '"/assets/hoksi/gallery/painted-football-1-cut.jpg"', '"/assets/hoksi/gallery/painted-football-1.jpg"'),
    '"/assets/hoksi/gallery/painted-football-2-cut.jpg"', '"/assets/hoksi/gallery/painted-football-2.jpg"'),
    '"width":1546,"height":906', '"width":1600,"height":1200'),
    '"width":1600,"height":739', '"width":1200,"height":1600'),
    '"width":1443,"height":850', '"width":1200,"height":1600'),
    '"width":1402,"height":730', '"width":1200,"height":1600'),
    '"width":1110,"height":660', '"width":1200,"height":1600'),
    '"width":905,"height":570', '"width":1200,"height":1600'),
    'in brown and gold. It reads', 'in brown and gold, held up in one hand. It reads'),
    'The painted football turned to show', 'The painted football, held up in one hand and turned to show'),
  updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
WHERE key = 'gallery';
