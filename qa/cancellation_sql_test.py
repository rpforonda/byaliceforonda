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

# Replay the exact move/proof/claim SQL, including the generated guards. SQLite
# tests the statements and transaction ordering, not Cloudflare's batch transport.
STORE = (ROOT / "worker/src/store.rs").read_text(encoding="utf-8")
SOURCE = re.sub(r"\\\n[ \t]*", " ", D1)


def section(start, end):
    return SOURCE.split(start, 1)[1].split(end, 1)[0]


def one_sql(block, pattern):
    matches = re.findall(pattern, block)
    if len(matches) != 1:
        raise AssertionError(f"expected one SQL statement, got {len(matches)}: {pattern}")
    return matches[0]


MOVE = section("fn move_statements(", "async fn insert_returning_id(")
GUARD_SOURCE = section("fn move_guard(", "const PROOF_COLS")
ADD = section("async fn add_proof(", "async fn proofs_for_order(")
CLAIM = section("async fn claim_invoice(", "async fn held_days(")
RELEASE = section("async fn release_invoice(", "async fn claim_invoice(")
PRICE = section("async fn save_prices(", "async fn release_invoice(")
FEEDBACK = section("async fn apply_feedback(", "async fn insert_message(")
MOVE_STATUS = one_sql(MOVE, r'"(UPDATE orders SET status = [^"]+)"')
MOVE_CLEAR = one_sql(MOVE, r'"(UPDATE proofs SET data = [^"]+)"')
ADD_INSERT = one_sql(ADD, r'"(INSERT INTO proofs \(order_id[^"]+)"')
ADD_DOOMED = one_sql(ADD, r'"(SELECT id FROM proofs WHERE order_id[^"]+)"')
ADD_DETACH = one_sql(ADD, r'"(UPDATE messages SET proof_id = NULL[^"]+)"')
ADD_REMOVE = one_sql(ADD, r'"(DELETE FROM proofs WHERE id IN[^"]+)"')
CLAIM_SQL = one_sql(CLAIM, r'"(UPDATE orders SET invoice_sent_at[^"]+)"')
CLAIM_CLEAR = one_sql(CLAIM, r'"(DELETE FROM earlier_invoices[^"]+)"')
CLAIM_KEEP = one_sql(CLAIM, r'"(INSERT INTO earlier_invoices[^"]+)"')
RELEASE_SQL = one_sql(RELEASE, r'"(UPDATE orders SET \(invoice_sent_at[^"]+)"')
RELEASE_CLEAR = one_sql(RELEASE, r'"(DELETE FROM earlier_invoices[^"]+)"')
# Frozen legacy statement, worker/src/d1.rs:448-458 at 2d15e4dba0729192f1270d57db05d2647ef2587a.
# It binds no agreement or attempt ID. Keep this separately from current SQL.
LEGACY_CLAIM_SQL = "UPDATE orders SET invoice_sent_at = ?1 WHERE id = ?2 AND (?3 OR invoice_sent_at IS NULL) RETURNING id"
PRICE_GUARD = one_sql(PRICE, r'"(\{\} AND EXISTS \(SELECT 1 FROM orders WHERE id[^"]+)"')
PRICE_CLEAR = one_sql(PRICE, r'"(UPDATE proofs SET data[^"]+)"')
PRICE_PENDING = one_sql(PRICE, r'"(UPDATE proofs SET state = \'pending\'[^"]+)"')
PRICE_WRITE = one_sql(PRICE, r'"(UPDATE orders SET invoice_enc[^"]+)"')
PRICE_REVOKE = one_sql(PRICE, r'"(, signature_enc = \'\'[^"]+)"')
HOLDING = re.findall(
    r"OrderStatus::(\w+)",
    STORE.split("pub const DATE_HOLDING", 1)[1].split("];", 1)[0],
)
HOLDING = ", ".join(
    "'" + re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower() + "'" for name in HOLDING
)
FREE_DAY = one_sql(GUARD_SOURCE, r'"( AND NOT EXISTS \(SELECT 1 FROM orders held[^"]+)"')
MOVE_GUARD = one_sql(GUARD_SOURCE, r'"(EXISTS \(SELECT 1 FROM orders o[^"]+)"')
FB_GUARD = one_sql(FEEDBACK, r'"(EXISTS \(SELECT 1 FROM orders WHERE id[^"]+\))"')
FB_FROM = one_sql(FEEDBACK, r'"( AND EXISTS \(SELECT 1 FROM orders WHERE id[^"]+\))"')
FB_MESSAGE = one_sql(FEEDBACK, r'"(INSERT INTO messages \(order_id[^"]+)"')
FB_SIGNATURE = one_sql(FEEDBACK, r'"(UPDATE orders SET signature_enc[^"]+)"')
FB_PROOF = one_sql(FEEDBACK, r'"(UPDATE proofs SET state[^"]+)"')
FB_STATUS = one_sql(FEEDBACK, r'"(UPDATE orders SET status[^"]+)"')


def move_guard(free):
    return MOVE_GUARD.replace("{free_day}", FREE_DAY.replace("{}", HOLDING) if free else "")


class OrderFlowStatements(unittest.TestCase):
    def setUp(self):
        self.make_order_db()
        self.migrate_invoice_attempt()

    def make_order_db(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript("""
            CREATE TABLE orders (
                id INTEGER PRIMARY KEY, status TEXT, needed_by TEXT, updated_at TEXT,
                invoice_enc TEXT, invoice_sent_at TEXT, signature_enc TEXT, signed_at TEXT
            );
            CREATE TABLE proofs (
                id INTEGER PRIMARY KEY, order_id INTEGER, created_at TEXT, note TEXT,
                state TEXT, content_type TEXT, size INTEGER, data BLOB
            );
            CREATE TABLE messages (
                id INTEGER PRIMARY KEY, order_id INTEGER, created_at TEXT, author TEXT,
                proof_id INTEGER, body_enc TEXT
            );
            CREATE TABLE blocked_days (day TEXT PRIMARY KEY);
            INSERT INTO orders VALUES
                (1,'received','2027-01-20','old','quote',NULL,'',NULL),
                (2,'received','2027-01-20','old','quote',NULL,'',NULL),
                (3,'received','2027-01-21','old','quote',NULL,'',NULL);
            INSERT INTO proofs VALUES
                (1,1,'old','pending note','pending','synthetic-model',2,X'0102'),
                (2,1,'old','approved note','approved','synthetic-model',2,X'0304'),
                (3,2,'old','other note','pending','synthetic-model',2,X'0506');
            INSERT INTO messages VALUES
                (1,1,'old','customer',1,'old body'),
                (2,1,'old','customer',2,'approved body'),
                (3,2,'old','customer',3,'other body');
            ALTER TABLE orders ADD COLUMN admin_notes_enc TEXT NOT NULL DEFAULT 'old notes';
        """)
    def migrate_invoice_attempt(self):
        self.db.executescript((ROOT / "migrations/0009_invoice_attempt.sql").read_text(encoding="utf-8"))

    def snapshot(self):
        return tuple(
            self.db.execute(f"SELECT * FROM {table} ORDER BY id").fetchall()
            for table in ("orders", "proofs", "messages")
        )

    def move(self, order, before, after, free=True, clear=False):
        guard = move_guard(free)
        with self.db:
            if clear:
                self.db.execute(MOVE_CLEAR.replace("{guard}", guard), (order, before, MODEL))
            return self.db.execute(
                MOVE_STATUS.replace("{guard}", guard), (order, before, after, STAMP)
            ).rowcount

    def add_proof(self, order, before, ids, free=True, content_type=MODEL):
        guard = move_guard(free)
        doomed = ADD_DOOMED.replace("{guard}", guard)
        import json
        with self.db:
            added = self.db.execute(
                ADD_INSERT.replace("{guard}", guard),
                (order, before, STAMP, "new note", "pending", content_type, 2, b"\x07\x08"),
            ).fetchall()
            for sql in (ADD_DETACH, ADD_REMOVE):
                self.db.execute(sql.replace("{doomed}", doomed), (order, before, json.dumps(ids)))
            moved = self.db.execute(
                MOVE_STATUS.replace("{guard}", guard),
                (order, before, "awaiting_feedback", STAMP),
            ).rowcount
        self.assertEqual(moved, int(bool(added)))
        return added

    def test_two_prechecked_confirmations_one_wins_and_ready_holds_day(self):
        self.assertEqual(self.move(1, "received", "confirmed"), 1)
        before = self.snapshot()
        self.assertEqual(self.move(2, "received", "confirmed"), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.move(1, "confirmed", "ready", free=False), 1)
        before = self.snapshot()
        self.assertEqual(self.move(2, "received", "confirmed"), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.move(1, "ready", "cancelled", free=False), 1)
        self.assertEqual(self.move(2, "received", "confirmed"), 1)

    def test_stale_move_cannot_clear_model(self):
        self.assertEqual(self.move(1, "received", "confirmed"), 1)
        before = self.snapshot()
        self.assertEqual(self.move(1, "received", "cancelled", free=False, clear=True), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.move(1, "confirmed", "cancelled", free=False, clear=True), 1)
        self.assertEqual(
            self.db.execute("SELECT id,data,size FROM proofs ORDER BY id").fetchall(),
            [(1,b"",0),(2,b"",0),(3,b"\x05\x06",2)],
        )

    def test_held_blocked_and_stale_proof_upload_never_detach_or_insert(self):
        self.assertEqual(self.move(1, "received", "ready"), 1)
        with self.db:
            self.db.execute("INSERT INTO blocked_days VALUES ('2027-01-21')")
        before = self.snapshot()
        self.assertEqual(self.add_proof(2, "received", [3]), [])
        self.assertEqual(self.add_proof(3, "received", []), [])
        self.assertEqual(self.add_proof(1, "received", [1, 2], free=False), [])
        self.assertEqual(self.snapshot(), before)
        [(new,)] = self.add_proof(1, "ready", [1, 2, 3], free=False)
        self.assertEqual(
            self.db.execute("SELECT id,state,data FROM proofs ORDER BY id").fetchall(),
            [(2,"approved",b"\x03\x04"),(3,"pending",b"\x05\x06"),(new,"pending",b"\x07\x08")],
        )
        self.assertEqual(
            self.db.execute("SELECT id,proof_id FROM messages ORDER BY id").fetchall(),
            [(1,None),(2,2),(3,3)],
        )

    def test_same_status_overlapping_uploads_do_not_leave_two_pending_versions(self):
        # Both uploads saw the same pending version before either wrote.
        self.assertEqual(self.move(1, "received", "awaiting_feedback"), 1)
        self.assertTrue(self.add_proof(1, "awaiting_feedback", [1], free=False))
        self.add_proof(1, "awaiting_feedback", [1], free=False)
        pending = self.db.execute(
            "SELECT id FROM proofs WHERE order_id=1 AND content_type=? AND state='pending'",
            (MODEL,),
        ).fetchall()
        self.assertEqual(len(pending), 1)
        self.assertEqual(self.db.execute("SELECT state FROM proofs WHERE id=2").fetchone(), ("approved",))

    def test_empty_replacement_list_still_replaces_newly_added_picture_only(self):
        self.assertEqual(self.move(1, "received", "awaiting_feedback"), 1)
        with self.db:
            self.db.execute(
                "INSERT INTO proofs VALUES (4,1,'old','photo','approved','image/png',2,X'090a')"
            )
        [(first,)] = self.add_proof(
            1, "awaiting_feedback", [], free=False, content_type="image/png"
        )
        [(second,)] = self.add_proof(
            1, "awaiting_feedback", [], free=False, content_type="image/jpeg"
        )
        self.assertNotEqual(first, second)
        rows = self.db.execute(
            "SELECT id,state,content_type FROM proofs WHERE order_id=1 ORDER BY id"
        ).fetchall()
        self.assertEqual(rows, [
            (1,"pending",MODEL), (2,"approved",MODEL), (4,"approved","image/png"),
            (second,"pending","image/jpeg"),
        ])
        before = self.snapshot()
        self.assertEqual(self.add_proof(
            1, "received", [], free=False, content_type="image/png"
        ), [])
        self.assertEqual(self.snapshot(), before)

    def test_failed_final_add_status_rolls_back_insert_and_replacement(self):
        before = self.snapshot()
        self.db.execute("""
            CREATE TRIGGER fail_move BEFORE UPDATE OF status ON orders
            BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END
        """)
        with self.assertRaisesRegex(sqlite3.IntegrityError, "synthetic failure"):
            self.add_proof(1, "received", [1, 2])
        self.assertEqual(self.snapshot(), before)

    def test_invoice_first_claim_and_explicit_resend(self):
        def claim(at, again, order=1):
            return self.db.execute(CLAIM_SQL, (at, order, again, 'id-' + at)).fetchall()

        self.assertEqual(claim("first", False), [(1,)])
        self.assertEqual(claim("second", False), [])
        self.assertEqual(self.db.execute("SELECT invoice_sent_at FROM orders WHERE id=1").fetchone(), ("first",))
        self.assertEqual(claim("second", True), [(1,)])
        self.assertEqual(claim("third", True), [(1,)])
        self.assertEqual(claim("fourth", False), [])
        self.assertEqual(claim("first", False, 2), [(2,)])
        self.assertEqual(claim("missing", True, 99), [])
        self.assertEqual(
            self.db.execute("SELECT invoice_sent_at FROM orders ORDER BY id").fetchall(),
            [("third",),("first",),(None,)],
        )


    def test_same_second_attempts_and_late_release(self):
        def claim(attempt, again=False):
            self.db.execute(CLAIM_CLEAR, (1,))
            self.db.execute(CLAIM_KEEP, (1, again))
            return self.db.execute(CLAIM_SQL, (STAMP, 1, again, attempt)).fetchall()

        def release(attempt):
            released = self.db.execute(RELEASE_SQL, (1, attempt)).fetchall()
            self.db.execute(RELEASE_CLEAR, (1, attempt))
            return released

        self.assertEqual(claim("a"), [(1,)])
        self.assertEqual(claim("b"), [])
        self.assertEqual(release("a"), [(1,)])
        self.assertEqual(claim("b"), [(1,)])
        before = self.snapshot()
        self.assertEqual(release("a"), [])
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.db.execute(
            "SELECT invoice_sent_at,invoice_attempt FROM orders WHERE id=1"
        ).fetchone(), (STAMP, "b"))
        self.assertEqual(release("b"), [(1,)])
        self.assertEqual(release("b"), [])

    def save_price(self, status, quote, signature, free=False, reopen=True):
        guard = PRICE_GUARD.replace("{}", move_guard(free), 1)
        def sql(statement):
            return statement.replace("{guard}", guard)
        read = (1, status, quote, signature)
        with self.db:
            self.db.execute(sql(PRICE_CLEAR), (*read, MODEL))
            if reopen:
                self.db.execute(sql(PRICE_PENDING), (*read, 2))
            return self.db.execute(
                sql(PRICE_WRITE).replace("{signature}", PRICE_REVOKE if reopen else ""),
                (*read, "new quote", "awaiting_feedback", STAMP, "new notes"),
            ).rowcount

    def test_combined_price_edit_compares_all_fields_before_any_write(self):
        self.db.execute("UPDATE orders SET signature_enc='original sig', signed_at='signed', invoice_sent_at='sent' WHERE id=1")
        for status, quote, signature, free in [
            ("confirmed", "quote", "original sig", False),
            ("received", "stale quote", "original sig", False),
            ("received", "quote", "stale signature", False),
        ]:
            before = self.snapshot()
            self.assertEqual(self.save_price(status, quote, signature, free), 0)
            self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.move(2, "received", "ready"), 1)
        before = self.snapshot()
        self.assertEqual(self.save_price("received", "quote", "original sig", True), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.move(2, "ready", "cancelled", free=False), 1)
        self.assertEqual(self.save_price("received", "quote", "original sig", True), 1)
        self.assertEqual(self.db.execute(
            "SELECT status,invoice_enc,admin_notes_enc,signature_enc,signed_at,invoice_sent_at FROM orders WHERE id=1"
        ).fetchone(), ("awaiting_feedback", "new quote", "new notes", "", None, None))
        self.assertEqual(self.db.execute("SELECT id,state,size FROM proofs ORDER BY id").fetchall(),
                         [(1,"pending",0),(2,"pending",0),(3,"pending",2)])

    def test_failed_final_price_statement_rolls_back_proof_changes(self):
        self.db.execute("UPDATE orders SET signature_enc='original sig' WHERE id=1")
        self.db.commit()
        self.db.execute("""
            CREATE TRIGGER refuse_price BEFORE UPDATE OF invoice_enc ON orders
            BEGIN SELECT RAISE(ABORT, 'synthetic final price failure'); END
        """)
        before = self.snapshot()
        with self.assertRaisesRegex(sqlite3.IntegrityError, "synthetic final price failure"):
            self.save_price("received", "quote", "original sig")
        self.assertEqual(self.snapshot(), before)

    def approve(self, before, invoice, proof=1, signature="signature"):
        # Binds the same six placeholders that the D1 adapter uses. The last
        # statement uses the adapter's replacement of pending with the new state.
        guard = FB_GUARD.replace("{blocked}", "'ready', 'completed', 'cancelled'")
        unmoved = FB_FROM.replace("{}", before)
        def sql(statement, g=guard):
            return statement.replace("{guard}", g).replace("{unmoved}", unmoved)

        with self.db:
            self.db.execute(sql(FB_MESSAGE), (1, proof, STAMP, "customer", "new body", invoice))
            self.db.execute(sql(FB_SIGNATURE), (1, proof, signature, STAMP, None, invoice))
            self.db.execute(sql(FB_PROOF), (1, proof, "approved", None, None, invoice))
            return self.db.execute(
                sql(FB_STATUS, guard.replace("state = 'pending'", "state = 'approved'")),
                (1, proof, "in_progress", STAMP, before, invoice),
            ).rowcount

    def test_feedback_stale_status_and_quote_are_atomic(self):
        self.assertEqual(self.move(1, "received", "awaiting_feedback"), 1)
        before = self.snapshot()
        self.assertEqual(self.approve("received", "quote"), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.approve("awaiting_feedback", "old quote"), 0)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.approve("awaiting_feedback", "quote"), 1)
        self.assertEqual(
            self.db.execute("SELECT status,signature_enc FROM orders WHERE id=1").fetchone(),
            ("in_progress", "signature"),
        )
        self.assertEqual(self.db.execute("SELECT state FROM proofs WHERE id=1").fetchone(), ("approved",))
        self.assertEqual(self.db.execute("SELECT count(*) FROM messages").fetchone(), (4,))


    def claim_named(self, attempt, again=False):
        with self.db:
            self.db.execute(CLAIM_CLEAR, (1,))
            self.db.execute(CLAIM_KEEP, (1, again))
            return self.db.execute(CLAIM_SQL, (STAMP, 1, again, attempt)).fetchall()

    def claim_legacy(self, again=False):
        with self.db:
            return self.db.execute(LEGACY_CLAIM_SQL, (STAMP, 1, again)).fetchall()

    def release_named(self, attempt):
        with self.db:
            released = self.db.execute(RELEASE_SQL, (1, attempt)).fetchall()
            self.db.execute(RELEASE_CLEAR, (1, attempt))
            return released

    def invoice_state(self):
        return self.db.execute(
            "SELECT invoice_sent_at,invoice_attempt FROM orders WHERE id=1"
        ).fetchone()

    def read_agreement(self):
        return self.db.execute(
            "SELECT invoice_enc,signature_enc FROM orders WHERE id=1"
        ).fetchone()

    def test_legacy_claims_refused_with_and_without_named_attempt(self):
        # Actual 0009 boundary: old automatic and manual paths both refuse,
        # including a manual attempt with the same timestamp as a named claim.
        self.db.execute("UPDATE orders SET signature_enc='signed A' WHERE id=1")
        self.assertEqual(self.claim_legacy(), [])
        self.assertEqual(self.claim_legacy(again=True), [])
        self.assertEqual(self.invoice_state(), (None, None))
        self.assertEqual(self.claim_named("A"), [(1,)])
        self.assertEqual(self.claim_legacy(), [])
        self.assertEqual(self.claim_legacy(again=True), [])
        self.assertEqual(self.invoice_state(), (STAMP, "A"))
        self.assertEqual(self.release_named("A"), [(1,)])
        self.assertEqual(self.invoice_state(), (None, None))
        self.assertEqual(self.claim_named("B"), [(1,)])

    def test_pre_migration_legacy_invoice_survives_failed_new_resend(self):
        # Seed the old database via the actual legacy claim before 0009.
        self.make_order_db()
        self.db.execute("UPDATE orders SET signature_enc='signed A' WHERE id=1")
        self.assertEqual(self.claim_legacy(), [(1,)])
        self.migrate_invoice_attempt()
        self.assertEqual(self.invoice_state(), (STAMP, None))
        self.assertEqual(self.claim_legacy(), [])
        self.assertEqual(self.claim_legacy(again=True), [])
        self.assertEqual(self.claim_named("C"), [])
        self.assertEqual(self.claim_named("C", again=True), [(1,)])
        self.assertEqual(self.invoice_state(), (STAMP, "C"))
        self.assertEqual(self.release_named("C"), [(1,)])
        self.assertEqual(self.invoice_state(), (STAMP, None))
        self.assertEqual(self.claim_named("D"), [])
        self.assertEqual(self.claim_legacy(again=True), [])

    def test_paused_legacy_reader_cannot_cover_renewed_agreement(self):
        # Model the legacy handler's read/render -> claim -> enqueue split,
        # using production D1 statements and synthetic agreement tokens in a
        # fake mailer. Does not execute the Rust renderer or HTTP transport.
        self.assertEqual(self.move(1, "received", "awaiting_feedback"), 1)
        self.assertEqual(self.approve("awaiting_feedback", "quote"), 1)
        old_pdf = self.read_agreement()
        self.assertEqual(old_pdf, ("quote", "signature"))
        # Old handler pauses after rendering A, before it claims by ID.
        self.assertEqual(self.save_price("in_progress", "quote", "signature"), 1)
        self.assertEqual(self.approve(
            "awaiting_feedback", "new quote", proof=2, signature="signature B"
        ), 1)
        new_pdf = self.read_agreement()
        self.assertEqual(new_pdf, ("new quote", "signature B"))
        self.assertEqual(self.invoice_state(), (None, None))
        queued = []
        old_claim = self.claim_legacy()
        if old_claim:
            queued.append(old_pdf)  # Legacy queues without a fresh agreement read.
        new_claim = self.claim_named("B")
        if new_claim:
            queued.append(new_pdf)
        self.assertEqual(
            (queued, new_claim, self.invoice_state()),
            ([new_pdf], [(1,)], (STAMP, "B")),
            "a stale legacy PDF must not count as the renewed agreement's invoice",
        )
        self.assertEqual(self.release_named("B"), [(1,)])
        self.assertEqual(self.invoice_state(), (None, None))
        self.assertEqual(self.claim_named("B-retry"), [(1,)])

    def test_already_approved_proof_cannot_move_order_or_claim_success(self):
        # Race: the order is still awaiting feedback, but the proof is already
        # decided. In particular, its state equals the stale requested result.
        self.assertEqual(self.move(1, "received", "awaiting_feedback"), 1)
        before = self.snapshot()
        self.assertEqual(self.approve("awaiting_feedback", "quote", proof=2), 0)
        self.assertEqual(self.snapshot(), before)


if __name__ == "__main__":
    unittest.main()
