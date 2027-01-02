-- The filament type a 3D print order chose (e.g. PETG), from the studio's filament list; ''
-- for other orders and for 3D orders placed while no filament was listed.
ALTER TABLE orders ADD COLUMN print_material TEXT NOT NULL DEFAULT '';
