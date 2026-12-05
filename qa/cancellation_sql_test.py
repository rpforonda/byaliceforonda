"""Replay the production cancellation statements in synthetic SQLite, not Cloudflare D1."""
import re
import sqlite3
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
D1 = (ROOT / "worker/src/d1.rs").read_text(encoding="utf-8")
# Extract the exact Rust format strings in order, dropping Rust's escaped newlines.
BLOCK = D1.split("async fn apply_feedback(", 1)[1].split("async fn insert_message(", 1)[0]
BLOCK = re.sub(r"\\\n[ \t]*", " ", BLOCK)
GUARD = re.search(r'let guard = format!\(\s*"([^"]+)"', BLOCK)[1].replace(
    "{blocked}", "'completed', 'cancelled'"
)
STATEMENTS = [
    query.replace("{guard}", GUARD)
    for query in re.findall(r'"(UPDATE (?:proofs SET data|orders SET status)[^"]+)"', BLOCK)
]
MODEL = "synthetic-model"
STAMP = "2026-12-05T00:00:00Z"


class CancellationStatements(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE orders (id INTEGER PRIMARY KEY, status TEXT, updated_at TEXT, invoice_enc TEXT);
            CREATE TABLE proofs (id INTEGER PRIMARY KEY, order_id INTEGER, content_type TEXT,
                                 data BLOB, size INTEGER, state TEXT);
            INSERT INTO orders (id,status) VALUES (1,'confirmed'), (2,'confirmed');
            INSERT INTO proofs VALUES
                (1,1,'synthetic-model',X'0102',2,'approved'),
                (2,1,'synthetic-photo',X'0304',2,'pending'),
                (3,2,'synthetic-model',X'0506',2,'pending');
        """)

    def cancel(self, expected):
        self.assertEqual(len(STATEMENTS), 2)
        self.assertTrue(STATEMENTS[0].startswith("UPDATE proofs "))
        with self.db:
            self.db.execute(STATEMENTS[0], (1, None, MODEL, None, expected, None))
            return self.db.execute(STATEMENTS[1], (1, None, "cancelled", STAMP, expected, None)).rowcount

    def proof_data(self):
        return self.db.execute("SELECT data, size FROM proofs ORDER BY id").fetchall()

    def test_current_status_clears_only_this_orders_model(self):
        self.assertEqual(self.cancel("confirmed"), 1)
        self.assertEqual(self.proof_data(), [(b"", 0), (b"\x03\x04", 2), (b"\x05\x06", 2)])
        self.assertEqual(
            self.db.execute("SELECT status FROM orders ORDER BY id").fetchall(),
            [("cancelled",), ("confirmed",)],
        )

    def test_stale_status_leaves_every_proof_intact(self):
        before = self.proof_data()
        self.assertEqual(self.cancel("awaiting_feedback"), 0)
        self.assertEqual(self.proof_data(), before)
        self.assertEqual(self.db.execute("SELECT status FROM orders WHERE id=1").fetchone(), ("confirmed",))

    def test_status_statement_failure_rolls_back_the_batch(self):
        self.db.execute("""
            CREATE TRIGGER reject_update BEFORE UPDATE OF status ON orders
            BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END
        """)
        before = self.proof_data()
        with self.assertRaisesRegex(sqlite3.IntegrityError, "synthetic failure"):
            self.cancel("confirmed")
        self.assertEqual(self.proof_data(), before)
        self.assertEqual(self.db.execute("SELECT status FROM orders WHERE id=1").fetchone(), ("confirmed",))


if __name__ == "__main__":
    unittest.main()
