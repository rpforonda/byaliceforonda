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


if __name__ == "__main__":
    unittest.main()
