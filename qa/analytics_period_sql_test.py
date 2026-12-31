#!/usr/bin/env python3
"""Run with python3 qa/analytics_period_sql_test.py (SQLite >= 3.35).

Uses the D1 adapter's SQL and real analytics schema on a throwaway SQLite DB.
It checks database behavior, not the Worker bindings or D1's batch transport.
"""
import json
from pathlib import Path
import re
import sqlite3
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
SOURCE = (ROOT / "worker/src/d1.rs").read_text(encoding="utf-8")
SCHEMA = (ROOT / "migrations-analytics/0001_init.sql").read_text(encoding="utf-8")
PLATFORM, DAY = "instagram", "2026-12-01"
STAMP = "2026-12-02T12:00:00Z"
FIGURES = ("reach_28d", "views_28d", "interactions_28d", "accounts_engaged_28d")
PERIOD = "period_days"


def method(name, next_name):
    start = SOURCE.index(f"async fn {name}(")
    end = SOURCE.index(f"async fn {next_name}(", start)
    return SOURCE[start:end]


def sql_in(source, prefix):
    matches = re.findall(r'"(' + re.escape(prefix) + r'[^"]*)"', source)
    if len(matches) != 1:
        raise AssertionError(f"Expected one SQL literal starting {prefix!r}")
    return re.sub(r"\\\n\s*", " ", matches[0])


def prepare_batch(path, period, figures):
    # Prepare both batches before either transaction. No DB read at prepare time.
    rows = {**figures, PERIOD: period}
    others = json.dumps([metric for metric in FIGURES if metric not in rows])
    statements = [(CLEANUP, (PLATFORM, DAY, others, PERIOD, 28, period))]
    if path == "single":
        statements.extend(
            (ONE_UPSERT, (PLATFORM, DAY, key, value, "manual", STAMP))
            for key, value in rows.items()
        )
    else:
        payload = json.dumps([(DAY, key, value) for key, value in rows.items()])
        statements.append((MANY_UPSERT, (PLATFORM, "import", STAMP, payload)))
    return statements


def run_batch(conn, statements):
    with conn:
        conn.execute("BEGIN IMMEDIATE")
        return [
            metric for sql, args in statements for (metric,) in conn.execute(sql, args)
        ]


SINGLE = method("put_daily", "daily_since")
MANY = method("put_daily_rows", "posts_since")
CLEANUP = sql_in(SOURCE, "DELETE FROM analytics_daily WHERE platform = ?1 AND day = ?2")
ONE_UPSERT = sql_in(SINGLE, "INSERT OR REPLACE INTO analytics_daily")
MANY_UPSERT = sql_in(MANY, "INSERT OR REPLACE INTO analytics_daily")


class AnalyticsPeriodSqlTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        file = Path(tmp.name) / "analytics.sqlite"
        self.a = sqlite3.connect(file)
        self.addCleanup(self.a.close)
        self.a.executescript(SCHEMA)
        self.b = sqlite3.connect(file)
        self.addCleanup(self.b.close)

    def rows(self, platform=PLATFORM, day=DAY):
        return dict(
            self.b.execute(
                "SELECT metric, value FROM analytics_daily WHERE platform = ? AND day = ?",
                (platform, day),
            )
        )

    def test_each_d1_path_decides_in_one_batch_without_database_preread(self):
        for path in (SINGLE, MANY):
            with self.subTest(path=path.splitlines()[0]):
                self.assertNotRegex(path, r"self\s*\.\s*(all|first|daily_since)\s*\(")
                self.assertEqual(path.count(".batch("), 1)
                self.assertLess(
                    path.index(".period_cleanup("),
                    path.index("INSERT OR REPLACE INTO analytics_daily"),
                )
                self.assertLess(
                    path.index("INSERT OR REPLACE INTO analytics_daily"),
                    path.index(".batch("),
                )
                self.assertIn("removed_metrics(&results[..cleanups])", path)

    def test_prepared_single_then_bulk_drops_first_writers_stale_reach(self):
        a = prepare_batch("single", 30, {"reach_28d": 800, "followers": 50})
        b = prepare_batch("bulk", 28, {"interactions_28d": 280})
        self.assertEqual(self.rows(), {})
        self.assertEqual(run_batch(self.a, a), [])
        self.assertEqual(run_batch(self.b, b), ["reach_28d"])
        self.assertEqual(self.rows(), {PERIOD: 28, "interactions_28d": 280, "followers": 50})

    def test_prepared_bulk_then_single_drops_first_writers_stale_interactions(self):
        a = prepare_batch("bulk", 30, {"interactions_28d": 100})
        b = prepare_batch("single", 7, {"reach_28d": 200})
        self.assertEqual(self.rows(), {})
        self.assertEqual(run_batch(self.a, a), [])
        self.assertEqual(run_batch(self.b, b), ["interactions_28d"])
        self.assertEqual(self.rows(), {PERIOD: 7, "reach_28d": 200})

    def test_legacy_28_day_rows_combine_then_period_change_is_scoped(self):
        keep = [("tiktok", DAY), (PLATFORM, "2026-11-30")]
        with self.a:
            for platform, day in [(PLATFORM, DAY), *keep]:
                self.a.execute(
                    ONE_UPSERT, (platform, day, "reach_28d", 800, "manual", STAMP)
                )
        a = prepare_batch("bulk", 28, {"interactions_28d": 280})
        b = prepare_batch("single", 7, {"views_28d": 400})
        self.assertEqual(run_batch(self.a, a), [])
        self.assertEqual(self.rows(), {PERIOD: 28, "reach_28d": 800, "interactions_28d": 280})
        self.assertCountEqual(run_batch(self.b, b), ["reach_28d", "interactions_28d"])
        self.assertEqual(self.rows(), {PERIOD: 7, "views_28d": 400})
        for platform, day in keep:
            self.assertEqual(self.rows(platform, day), {"reach_28d": 800})

    def test_failed_upsert_rolls_back_cleanup(self):
        a = prepare_batch("single", 30, {"reach_28d": 800})
        invalid = prepare_batch("bulk", 28, {"interactions_28d": None})
        run_batch(self.a, a)
        with self.assertRaises(sqlite3.IntegrityError):
            run_batch(self.b, invalid)
        self.assertEqual(self.rows(), {PERIOD: 30, "reach_28d": 800})



# Rotation reads encrypted fields, then writes only if every field still matches.
# Synthetic values deliberately differ per column so a swapped bind cannot pass.
ORDER_FIELDS = ("name_enc", "email_enc", "phone_enc", "address_enc", "design_enc",
                "admin_notes_enc", "email_hmac", "invoice_enc", "signature_enc")
INQUIRY_FIELDS = ("name_enc", "email_enc", "company_enc", "website_enc",
                  "budget_enc", "timeline_enc", "message_enc", "admin_notes_enc")
ROTATE_ORDER = sql_in(method("replace_order_pii", "orders_by_email_hmac"), "UPDATE orders SET")
ROTATE_INQUIRY = sql_in(method("replace_inquiry_pii", "delete_order"), "UPDATE inquiries SET")
ROTATE_PROOF = sql_in(method("replace_proof_crypto", "apply_feedback"), "UPDATE proofs SET")
ROTATE_SETTING = sql_in(method("replace_analytics_setting", "analytics_setting"), "UPDATE analytics_settings SET")


class RotationCompareAndSetSqlTest(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript(SCHEMA)
        for table, fields in (("orders", ORDER_FIELDS), ("inquiries", INQUIRY_FIELDS)):
            self.db.execute(
                f"CREATE TABLE {table} (id INTEGER PRIMARY KEY, "
                + ", ".join(f"{field} TEXT NOT NULL" for field in fields)
                + ", updated_at TEXT NOT NULL)"
            )
        self.db.executescript("""
            CREATE TABLE proofs (id INTEGER PRIMARY KEY, note TEXT NOT NULL, data BLOB NOT NULL);
            INSERT INTO proofs VALUES (1, 'original-note', X'0102'), (2, 'other-note', X'0304');
            INSERT INTO analytics_settings VALUES
                ('instagram:token', 'old-ig', 'old-time'),
                ('tiktok:token', 'old-tt', 'old-time');
        """)

    def rows(self, table):
        return self.db.execute(f"SELECT * FROM {table} ORDER BY 1").fetchall()

    def check_pii(self, table, fields, sql):
        old = tuple(f"old-{field}" for field in fields)
        new = tuple(f"new-{field}" for field in fields)
        other = tuple(f"other-{field}" for field in fields)
        marks = ", ".join("?" for _ in range(len(fields) + 2))
        self.db.execute(f"INSERT INTO {table} VALUES ({marks})", (1, *old, "original-time"))
        self.db.execute(f"INSERT INTO {table} VALUES ({marks})", (2, *other, "other-time"))
        # Every single-field change must refuse, even if all other fields match.
        for i, field in enumerate(fields):
            with self.subTest(field=field):
                self.db.execute(f"UPDATE {table} SET {field} = ? WHERE id = 1", (f"raced-{field}",))
                before = self.rows(table)
                self.assertEqual(self.db.execute(sql, (*new, *old, 1)).fetchall(), [])
                self.assertEqual(self.rows(table), before)
                self.db.execute(f"UPDATE {table} SET {field} = ? WHERE id = 1", (old[i],))
        # Missing target is a refusal. A matching target succeeds exactly once.
        before = self.rows(table)
        self.assertEqual(self.db.execute(sql, (*new, *old, 99)).fetchall(), [])
        self.assertEqual(self.rows(table), before)
        self.assertEqual(self.db.execute(sql, (*new, *old, 1)).fetchall(), [(1,)])
        self.assertEqual(self.rows(table), [(1, *new, "original-time"), (2, *other, "other-time")])
        after = self.rows(table)
        self.assertEqual(self.db.execute(sql, (*new, *old, 1)).fetchall(), [])
        self.assertEqual(self.rows(table), after)

    def test_rotation_order_compares_every_encrypted_field(self):
        self.check_pii("orders", ORDER_FIELDS, ROTATE_ORDER)

    def test_rotation_inquiry_compares_every_encrypted_field(self):
        self.check_pii("inquiries", INQUIRY_FIELDS, ROTATE_INQUIRY)

    def test_rotation_proof_cannot_restore_wiped_bytes(self):
        self.db.execute("UPDATE proofs SET data = X'' WHERE id = 1")
        before = self.rows("proofs")
        self.assertEqual(self.db.execute(ROTATE_PROOF, ("rotated", b"new", 1, 2)).fetchall(), [])
        self.assertEqual(self.rows("proofs"), before)
        self.assertEqual(self.db.execute(ROTATE_PROOF, ("rotated", b"new", 99, 2)).fetchall(), [])
        self.assertEqual(self.rows("proofs"), before)
        # A different, unchanged proof can still be rotated.
        self.assertEqual(self.db.execute(ROTATE_PROOF, ("rotated-other", b"new", 2, 2)).fetchall(), [(2,)])
        self.assertEqual(self.rows("proofs"), [(1, "original-note", b""), (2, "rotated-other", b"new")])

    def test_rotation_setting_respects_replacement_and_disconnect(self):
        self.db.execute("UPDATE analytics_settings SET value = 'new-signin', updated_at = 'new-time' WHERE key = 'instagram:token'")
        before = self.rows("analytics_settings")
        self.assertEqual(self.db.execute(ROTATE_SETTING, ("rotated-old", STAMP, "instagram:token", "old-ig")).fetchall(), [])
        self.assertEqual(self.rows("analytics_settings"), before)
        self.db.execute("DELETE FROM analytics_settings WHERE key = 'instagram:token'")
        before = self.rows("analytics_settings")
        self.assertEqual(self.db.execute(ROTATE_SETTING, ("rotated-old", STAMP, "instagram:token", "new-signin")).fetchall(), [])
        self.assertEqual(self.rows("analytics_settings"), before)
        self.assertEqual(self.db.execute(ROTATE_SETTING, ("rotated-tt", STAMP, "tiktok:token", "old-tt")).fetchall(), [("tiktok:token",)])
        self.assertEqual(self.rows("analytics_settings"), [("tiktok:token", "rotated-tt", STAMP)])


if __name__ == "__main__":
    unittest.main()
