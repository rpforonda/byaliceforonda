"""Independent migration contract. Disposable SQLite only, never a shared database."""
import argparse
from contextlib import closing
from pathlib import Path
import sqlite3
import unittest


def migrations(db, paths):
    db.execute("PRAGMA foreign_keys=ON")
    for path in paths:
        db.executescript(path.read_text(encoding="utf-8"))


def seed_order(db):
    return db.execute(
        """INSERT INTO orders
          (order_number,kind,status,created_at,updated_at,needed_by,occasion,
           delivery,payment,name_enc,email_enc,phone_enc,address_enc,design_enc,admin_notes_enc,email_hmac)
        VALUES ('HH-QA000001','banner','received','2027-01-01T00:00:00.000Z',
         '2027-01-01T00:00:00.000Z','2027-01-20','birthday','pickup','cash',
         'fixture_ciphertext','fixture_ciphertext','','','fixture_ciphertext','','fixture_hash')
        RETURNING id"""
    ).fetchone()[0]


class MigrationContracts(unittest.TestCase):
    def db(self):
        conn = sqlite3.connect(":memory:")
        self.addCleanup(conn.close)
        migrations(conn, PATHS)
        return conn

    def test_new_database_has_no_seed_orders_or_orphans(self):
        db = self.db()
        self.assertEqual(db.execute("PRAGMA integrity_check").fetchall(), [("ok",)])
        self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])
        for table in ("orders", "order_tokens", "messages", "proofs", "inquiries", "gallery_images"):
            self.assertEqual(db.execute(f"SELECT count(*) FROM {table}").fetchone(), (0,), table)

    def test_upgrade_preserves_existing_order_token_and_invoice_defaults(self):
        with closing(sqlite3.connect(":memory:")) as db:
            migrations(db, PATHS[:1])
            order = seed_order(db)
            db.execute(
                "INSERT INTO order_tokens(token_hash,order_id,created_at) VALUES (?,?,?)",
                ("fixture-token-hash", order, "2027-01-01T00:00:00.000Z"),
            )
            migrations(db, PATHS[1:])
            self.assertEqual(
                db.execute("SELECT order_id, expires_at FROM order_tokens").fetchone(),
                (order, None),
            )
            self.assertEqual(
                db.execute("SELECT email_enc, invoice_enc, signature_enc FROM orders").fetchone(),
                ("fixture_ciphertext", "", ""),
            )
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])

    def test_delete_cascades_through_proof_message_and_token(self):
        db = self.db()
        order = seed_order(db)
        proof = db.execute(
            """INSERT INTO proofs (order_id,created_at,state,content_type,size,data)
               VALUES (?, '2027-01-01T00:00:00.000Z', 'pending','image/png',1,X'00')
               RETURNING id""", (order,),
        ).fetchone()[0]
        db.execute(
            """INSERT INTO messages (order_id,created_at,author,proof_id,body_enc)
               VALUES (?, '2027-01-01T00:00:00.000Z','studio',?,'fixture_ciphertext')""",
            (order, proof),
        )
        db.execute("INSERT INTO order_tokens VALUES ('fixture-token-hash',?,'2027-01-01',NULL)", (order,))
        db.execute("DELETE FROM orders WHERE id=?", (order,))
        for table in ("order_tokens", "proofs", "messages"):
            self.assertEqual(db.execute(f"SELECT count(*) FROM {table}").fetchone(), (0,), table)
        self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])

    def test_deleted_gallery_ids_are_not_reassigned(self):
        db = self.db()
        insert = """INSERT INTO gallery_images (created_at,content_type,size,data)
                    VALUES ('2027-01-01','image/png',1,X'00') RETURNING id"""
        first = db.execute(insert).fetchone()[0]
        db.execute("DELETE FROM gallery_images WHERE id=?", (first,))
        second = db.execute(insert).fetchone()[0]
        self.assertGreater(second, first)

    def test_rate_limit_storage_distinguishes_windows(self):
        db = self.db()
        insert = "INSERT INTO rate_limits VALUES ('fixture-ip-hash:order',?,1)"
        db.execute(insert, (100,))
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(insert, (100,))
        db.execute(insert, (200,))
        self.assertEqual(db.execute("SELECT count(*) FROM rate_limits").fetchone(), (2,))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, default=Path.cwd())
    args = p.parse_args()
    PATHS = sorted((args.root / "migrations").glob("*.sql"))
    if len(PATHS) < 5 or PATHS[0].name != "0001_init.sql":
        p.error("expected pinned Hoksi Haus migrations, including the gallery migration")
         # Nonzero, never a silent skip for missing migrations.
    result = unittest.TextTestRunner(verbosity=2).run(
        unittest.defaultTestLoader.loadTestsFromTestCase(MigrationContracts)
    )
    raise SystemExit(not result.wasSuccessful())
