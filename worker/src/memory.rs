//! In-memory [`Store`] for tests and native runs. Mirrors the D1 schema's behaviour (unique
//! order numbers, newest-first lists).

use crate::analytics::store::{
    AccountRow, AnalyticsStore, Change, Collected, Connection, ConnectionChange, DailyValue,
    FIRST_FIGURES, Figures, PostRow, by_day, setting_key, superseded,
};
use crate::store::*;
use async_trait::async_trait;
use orders::analytics::Platform;
use orders::api::{InquiryStatus, OrderStatus, ProofState};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

#[derive(Default, Debug)]
pub struct MemoryState {
    pub orders: Vec<OrderRow>,
    /// token hash → (order id, expires at)
    pub tokens: HashMap<String, (i64, String)>,
    /// (order id, attempt, sent at) of invoices that were sent again, oldest first
    pub earlier_invoices: Vec<(i64, Option<String>, String)>,
    pub proofs: Vec<(ProofMeta, Vec<u8>)>,
    pub messages: Vec<MessageRow>,
    pub inquiries: Vec<InquiryRow>,
    pub rate_limits: HashMap<(String, i64), u32>,
    pub blocked_days: Vec<String>,
    pub settings: HashMap<String, String>,
    /// id → (content type, bytes)
    pub gallery: BTreeMap<i64, (String, Vec<u8>)>,
    pub analytics: AnalyticsMemory,
    next_id: i64,
}

#[derive(Default, Debug)]
pub struct AnalyticsMemory {
    pub accounts: Vec<AccountRow>,
    /// (platform, day, metric) → value
    pub daily: BTreeMap<(&'static str, String, String), f64>,
    pub posts: Vec<(Platform, PostRow)>,
    pub audience: Vec<(Platform, String, String, f64)>,
    pub settings: HashMap<String, String>,
}

#[derive(Default, Debug)]
pub struct MemoryStore {
    pub state: RefCell<MemoryState>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn order_count(&self) -> usize {
        self.state.borrow().orders.len()
    }
    pub fn inquiry_count(&self) -> usize {
        self.state.borrow().inquiries.len()
    }
    fn with_inquiry(&self, id: i64, f: impl FnOnce(&mut InquiryRow)) -> StoreResult<()> {
        let mut s = self.state.borrow_mut();
        let q = s
            .inquiries
            .iter_mut()
            .find(|q| q.id == id)
            .ok_or(StoreError::Other("no such inquiry".into()))?;
        f(q);
        Ok(())
    }
    /// Whether [`Store::move_order`] would make this move now.
    fn can_move(&self, m: &StatusMove<'_>) -> bool {
        let s = self.state.borrow();
        let Some(order) = s
            .orders
            .iter()
            .find(|o| o.id == m.order_id && o.order.status == m.from)
        else {
            return false;
        };
        let day = &order.order.needed_by;
        let taken = || {
            s.blocked_days.contains(day)
                || s.orders.iter().any(|o| {
                    o.id != m.order_id
                        && o.order.needed_by == *day
                        && DATE_HOLDING.contains(&o.order.status)
                })
        };
        !(m.needs_free_day && taken())
    }
    /// Deletes these proofs of the order, except approved ones, and unties their messages.
    /// Returns whether any was there to delete.
    fn delete_proofs(&self, order_id: i64, ids: &[i64]) -> bool {
        let mut s = self.state.borrow_mut();
        let doomed: Vec<i64> = s
            .proofs
            .iter()
            .filter(|(m, _)| {
                m.order_id == order_id && m.state != ProofState::Approved && ids.contains(&m.id)
            })
            .map(|(m, _)| m.id)
            .collect();
        s.proofs.retain(|(m, _)| !doomed.contains(&m.id));
        for m in &mut s.messages {
            if m.proof_id.is_some_and(|p| doomed.contains(&p)) {
                m.proof_id = None;
            }
        }
        !doomed.is_empty()
    }
    fn clear_proof_data(&self, order_id: i64, content_type: &str) {
        for (m, d) in self.state.borrow_mut().proofs.iter_mut() {
            if m.order_id == order_id && m.content_type == content_type {
                m.size = 0;
                d.clear();
            }
        }
    }
    fn next_id(&self) -> i64 {
        let mut s = self.state.borrow_mut();
        s.next_id += 1;
        s.next_id
    }
    fn with_order(&self, id: i64, f: impl FnOnce(&mut OrderRow)) -> StoreResult<()> {
        let mut s = self.state.borrow_mut();
        let o = s
            .orders
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or(StoreError::Other("no such order".into()))?;
        f(o);
        Ok(())
    }
}

#[async_trait(?Send)]
impl Store for MemoryStore {
    async fn insert_order(&self, order: &NewOrder) -> StoreResult<i64> {
        if self
            .state
            .borrow()
            .orders
            .iter()
            .any(|o| o.order.order_number == order.order_number)
        {
            return Err(StoreError::Conflict);
        }
        let id = self.next_id();
        self.state.borrow_mut().orders.push(OrderRow {
            id,
            updated_at: order.created_at.clone(),
            order: order.clone(),
            signed_at: None,
            invoice_sent_at: None,
            invoice_attempt: None,
        });
        Ok(id)
    }
    async fn order_by_number(&self, n: &str) -> StoreResult<Option<OrderRow>> {
        Ok(self
            .state
            .borrow()
            .orders
            .iter()
            .find(|o| o.order.order_number == n)
            .cloned())
    }
    async fn order_by_token_hash(&self, h: &str, now: &str) -> StoreResult<Option<OrderRow>> {
        let s = self.state.borrow();
        Ok(s.tokens
            .get(h)
            .filter(|(_, exp)| exp.as_str() > now)
            .and_then(|(id, _)| s.orders.iter().find(|o| o.id == *id))
            .cloned())
    }
    async fn list_orders(&self, status: Option<OrderStatus>) -> StoreResult<Vec<OrderRow>> {
        let mut v: Vec<OrderRow> = self
            .state
            .borrow()
            .orders
            .iter()
            .filter(|o| status.is_none_or(|s| o.order.status == s))
            .cloned()
            .collect();
        v.sort_by(|a, b| {
            b.order
                .created_at
                .cmp(&a.order.created_at)
                .then(b.id.cmp(&a.id))
        });
        Ok(v)
    }
    async fn move_order(&self, m: &StatusMove<'_>) -> StoreResult<bool> {
        if !self.can_move(m) {
            return Ok(false);
        }
        self.with_order(m.order_id, |o| {
            o.order.status = m.to;
            o.updated_at = m.now.into();
        })?;
        if let Some(kind) = m.clear_proof_type {
            self.clear_proof_data(m.order_id, kind);
        }
        Ok(true)
    }
    async fn set_admin_notes(&self, id: i64, enc: &str, now: &str) -> StoreResult<()> {
        self.with_order(id, |o| {
            o.order.pii.admin_notes_enc = enc.into();
            o.updated_at = now.into();
        })
    }
    async fn replace_order_pii(
        &self,
        id: i64,
        old: &OrderPii,
        new: &OrderPii,
    ) -> StoreResult<bool> {
        let mut state = self.state.borrow_mut();
        let mut orders = state.orders.iter_mut();
        let Some(o) = orders.find(|o| o.id == id && o.order.pii == *old) else {
            return Ok(false);
        };
        o.order.pii = new.clone();
        Ok(true)
    }
    async fn orders_by_email_hmac(&self, h: &str) -> StoreResult<Vec<OrderRow>> {
        let mut v = self.list_orders(None).await?;
        v.retain(|o| o.order.pii.email_hmac == h);
        Ok(v)
    }
    async fn save_prices(&self, w: &PriceWrite<'_>) -> StoreResult<bool> {
        let id = w.order.order_id;
        let current = self.state.borrow().orders.iter().any(|o| {
            o.id == id
                && o.order.pii.invoice_enc == w.invoice_was
                && o.order.pii.signature_enc == w.signature_was
        });
        if !current || !self.move_order(&w.order).await? {
            return Ok(false);
        }
        self.with_order(id, |o| {
            o.order.pii.invoice_enc = w.invoice_enc.into();
            if let Some(notes) = w.admin_notes_enc {
                o.order.pii.admin_notes_enc = notes.into();
            }
            if w.sign_again.is_some() {
                o.order.pii.signature_enc.clear();
                o.signed_at = None;
                o.invoice_sent_at = None;
            }
        })?;
        if let Some(pid) = w.sign_again.and_then(|a| a.proof_id)
            && let Some((m, _)) = self
                .state
                .borrow_mut()
                .proofs
                .iter_mut()
                .find(|(m, _)| m.id == pid && m.order_id == id)
        {
            m.state = ProofState::Pending;
        }
        Ok(true)
    }
    async fn claim_invoice(
        &self,
        id: i64,
        attempt: &str,
        at: &str,
        again: bool,
    ) -> StoreResult<bool> {
        let mut before = None;
        let mut claimed = false;
        self.with_order(id, |o| {
            claimed = again || o.invoice_sent_at.is_none();
            if claimed {
                let sent_at = o.invoice_sent_at.replace(at.into());
                let sent_by = o.invoice_attempt.replace(attempt.into());
                before = sent_at.map(|at| (id, sent_by, at));
            }
        })?;
        if claimed {
            let earlier = &mut self.state.borrow_mut().earlier_invoices;
            if before.is_none() {
                earlier.retain(|(order, ..)| *order != id);
            }
            earlier.extend(before);
        }
        Ok(claimed)
    }
    async fn release_invoice(&self, id: i64, attempt: &str) -> StoreResult<bool> {
        let mut s = self.state.borrow_mut();
        let MemoryState {
            orders,
            earlier_invoices: earlier,
            ..
        } = &mut *s;
        let Some(o) = orders
            .iter_mut()
            .find(|o| o.id == id && o.invoice_sent_by(attempt))
        else {
            earlier.retain(|(order, by, _)| *order != id || by.as_deref() != Some(attempt));
            return Ok(false);
        };
        let last = earlier.iter().rposition(|(order, ..)| *order == id);
        (o.invoice_attempt, o.invoice_sent_at) = match last.map(|i| earlier.remove(i)) {
            Some((_, by, at)) => (by, Some(at)),
            None => (None, None),
        };
        Ok(true)
    }
    async fn held_days(&self, from: &str) -> StoreResult<Vec<(String, String)>> {
        let mut v: Vec<(String, String)> = self
            .state
            .borrow()
            .orders
            .iter()
            .filter(|o| {
                DATE_HOLDING.contains(&o.order.status) && o.order.needed_by.as_str() >= from
            })
            .map(|o| (o.order.needed_by.clone(), o.order.order_number.clone()))
            .collect();
        v.sort();
        Ok(v)
    }
    async fn blocked_days(&self, from: &str) -> StoreResult<Vec<String>> {
        let mut v: Vec<String> = self
            .state
            .borrow()
            .blocked_days
            .iter()
            .filter(|d| d.as_str() >= from)
            .cloned()
            .collect();
        v.sort();
        Ok(v)
    }
    async fn block_day(&self, day: &str, _now: &str) -> StoreResult<()> {
        let mut s = self.state.borrow_mut();
        if !s.blocked_days.iter().any(|d| d == day) {
            s.blocked_days.push(day.into());
        }
        Ok(())
    }
    async fn unblock_day(&self, day: &str) -> StoreResult<()> {
        self.state.borrow_mut().blocked_days.retain(|d| d != day);
        Ok(())
    }
    async fn setting(&self, key: &str) -> StoreResult<Option<String>> {
        Ok(self.state.borrow().settings.get(key).cloned())
    }
    async fn insert_gallery_image(
        &self,
        _created_at: &str,
        content_type: &str,
        data: &[u8],
    ) -> StoreResult<i64> {
        let id = self.next_id();
        self.state
            .borrow_mut()
            .gallery
            .insert(id, (content_type.into(), data.to_vec()));
        Ok(id)
    }
    async fn gallery_image(&self, id: i64) -> StoreResult<Option<(String, Vec<u8>)>> {
        Ok(self.state.borrow().gallery.get(&id).cloned())
    }
    async fn gallery_image_ids(&self) -> StoreResult<Vec<i64>> {
        Ok(self.state.borrow().gallery.keys().copied().collect())
    }
    async fn delete_gallery_image(&self, id: i64) -> StoreResult<()> {
        self.state.borrow_mut().gallery.remove(&id);
        Ok(())
    }
    async fn set_setting(&self, key: &str, value: &str, _now: &str) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .settings
            .insert(key.into(), value.into());
        Ok(())
    }
    async fn insert_token(
        &self,
        order_id: i64,
        h: &str,
        _now: &str,
        expires_at: &str,
    ) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .tokens
            .insert(h.to_string(), (order_id, expires_at.to_string()));
        Ok(())
    }
    async fn revoke_tokens(&self, order_id: i64) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .tokens
            .retain(|_, (id, _)| *id != order_id);
        Ok(())
    }
    async fn add_proof(
        &self,
        meta: &ProofMeta,
        data: &[u8],
        replaces: &[i64],
        m: &StatusMove<'_>,
    ) -> StoreResult<Option<i64>> {
        if !self.move_order(m).await? {
            return Ok(None);
        }
        // Any of its kind counts, also one that another upload added meanwhile.
        let replaces: Vec<i64> = self
            .proofs_for_order(meta.order_id)
            .await?
            .into_iter()
            .filter(|p| {
                replaces.contains(&p.id) || same_proof_kind(&p.content_type, &meta.content_type)
            })
            .map(|p| p.id)
            .collect();
        self.delete_proofs(meta.order_id, &replaces);
        let id = self.next_id();
        let mut meta = meta.clone();
        meta.id = id;
        self.state.borrow_mut().proofs.push((meta, data.to_vec()));
        Ok(Some(id))
    }
    async fn proofs_for_order(&self, order_id: i64) -> StoreResult<Vec<ProofMeta>> {
        Ok(self
            .state
            .borrow()
            .proofs
            .iter()
            .filter(|(m, _)| m.order_id == order_id)
            .map(|(m, _)| m.clone())
            .collect())
    }
    async fn proof_meta(&self, id: i64) -> StoreResult<Option<ProofMeta>> {
        Ok(self
            .state
            .borrow()
            .proofs
            .iter()
            .find(|(m, _)| m.id == id)
            .map(|(m, _)| m.clone()))
    }
    async fn proof_data(&self, id: i64) -> StoreResult<Option<Vec<u8>>> {
        Ok(self
            .state
            .borrow()
            .proofs
            .iter()
            .find(|(m, _)| m.id == id)
            .map(|(_, d)| d.clone()))
    }
    async fn all_proofs(&self) -> StoreResult<Vec<ProofMeta>> {
        Ok(self
            .state
            .borrow()
            .proofs
            .iter()
            .map(|(m, _)| m.clone())
            .collect())
    }
    async fn remove_proof(&self, order_id: i64, proof_id: i64, now: &str) -> StoreResult<bool> {
        let pending = |s: &MemoryState| {
            s.proofs
                .iter()
                .any(|(m, _)| m.order_id == order_id && m.state == ProofState::Pending)
        };
        let waited = pending(&self.state.borrow());
        if !self.delete_proofs(order_id, &[proof_id]) {
            return Ok(false);
        }
        if waited && !pending(&self.state.borrow()) {
            self.with_order(order_id, |o| {
                if o.order.status == OrderStatus::AwaitingFeedback {
                    o.order.status = OrderStatus::Confirmed;
                    o.updated_at = now.into();
                }
            })?;
        }
        Ok(true)
    }
    async fn replace_proof_crypto(
        &self,
        id: i64,
        old_len: usize,
        note_enc: &str,
        data_enc: &[u8],
    ) -> StoreResult<bool> {
        let mut state = self.state.borrow_mut();
        let Some((m, d)) = state
            .proofs
            .iter_mut()
            .find(|(m, d)| m.id == id && d.len() == old_len)
        else {
            return Ok(false);
        };
        m.note = note_enc.into();
        *d = data_enc.to_vec();
        Ok(true)
    }
    async fn apply_feedback(&self, w: &FeedbackWrite<'_>) -> StoreResult<bool> {
        let open = {
            let s = self.state.borrow();
            let order_ok = s.orders.iter().any(|o| {
                o.id == w.order_id
                    && !w.blocking().contains(&o.order.status)
                    && w.status.is_none_or(|(from, _)| o.order.status == from)
                    && w.invoice_enc
                        .is_none_or(|enc| o.order.pii.invoice_enc == enc)
            });
            let proof_ok = w.proof.is_none_or(|(pid, _)| {
                s.proofs.iter().any(|(m, _)| {
                    m.id == pid && m.order_id == w.order_id && m.state == ProofState::Pending
                })
            });
            order_ok && proof_ok
        };
        if !open {
            return Ok(false);
        }
        if let Some(m) = w.message {
            self.insert_message(m).await?;
        }
        self.with_order(w.order_id, |o| {
            if let Some(sig) = w.signature_enc {
                if !o.order.pii.signature_enc.is_empty() {
                    o.invoice_sent_at = None;
                }
                o.order.pii.signature_enc = sig.into();
                o.signed_at = Some(w.now.into());
            }
            if let Some((_, to)) = w.status {
                o.order.status = to;
                o.updated_at = w.now.into();
            }
        })?;
        if let Some(kind) = w.clear_proof_type {
            self.clear_proof_data(w.order_id, kind);
        }
        if let Some((pid, state)) = w.proof
            && let Some((m, _)) = self
                .state
                .borrow_mut()
                .proofs
                .iter_mut()
                .find(|(m, _)| m.id == pid)
        {
            m.state = state;
        }
        Ok(true)
    }
    async fn insert_message(&self, msg: &MessageRow) -> StoreResult<i64> {
        let id = self.next_id();
        let mut m = msg.clone();
        m.id = id;
        self.state.borrow_mut().messages.push(m);
        Ok(id)
    }
    async fn messages_for_order(&self, order_id: i64) -> StoreResult<Vec<MessageRow>> {
        Ok(self
            .state
            .borrow()
            .messages
            .iter()
            .filter(|m| m.order_id == order_id)
            .cloned()
            .collect())
    }
    async fn all_messages(&self) -> StoreResult<Vec<MessageRow>> {
        Ok(self.state.borrow().messages.clone())
    }
    async fn set_message_body(&self, id: i64, enc: &str) -> StoreResult<()> {
        if let Some(m) = self
            .state
            .borrow_mut()
            .messages
            .iter_mut()
            .find(|m| m.id == id)
        {
            m.body_enc = enc.into();
        }
        Ok(())
    }
    async fn insert_inquiry(&self, q: &NewInquiry) -> StoreResult<i64> {
        if self
            .state
            .borrow()
            .inquiries
            .iter()
            .any(|r| r.inquiry.reference == q.reference)
        {
            return Err(StoreError::Conflict);
        }
        let id = self.next_id();
        self.state.borrow_mut().inquiries.push(InquiryRow {
            id,
            updated_at: q.created_at.clone(),
            inquiry: q.clone(),
        });
        Ok(id)
    }
    async fn inquiry_by_reference(&self, r: &str) -> StoreResult<Option<InquiryRow>> {
        Ok(self
            .state
            .borrow()
            .inquiries
            .iter()
            .find(|q| q.inquiry.reference == r)
            .cloned())
    }
    async fn list_inquiries(&self, status: Option<InquiryStatus>) -> StoreResult<Vec<InquiryRow>> {
        let mut v: Vec<InquiryRow> = self
            .state
            .borrow()
            .inquiries
            .iter()
            .filter(|q| status.is_none_or(|s| q.inquiry.status == s))
            .cloned()
            .collect();
        v.sort_by(|a, b| {
            b.inquiry
                .created_at
                .cmp(&a.inquiry.created_at)
                .then(b.id.cmp(&a.id))
        });
        Ok(v)
    }
    async fn set_inquiry_status(
        &self,
        id: i64,
        status: InquiryStatus,
        now: &str,
    ) -> StoreResult<()> {
        self.with_inquiry(id, |q| {
            q.inquiry.status = status;
            q.updated_at = now.into();
        })
    }
    async fn set_inquiry_admin_notes(&self, id: i64, enc: &str, now: &str) -> StoreResult<()> {
        self.with_inquiry(id, |q| {
            q.inquiry.pii.admin_notes_enc = enc.into();
            q.updated_at = now.into();
        })
    }
    async fn replace_inquiry_pii(
        &self,
        id: i64,
        old: &InquiryPii,
        new: &InquiryPii,
    ) -> StoreResult<bool> {
        let mut state = self.state.borrow_mut();
        let mut inquiries = state.inquiries.iter_mut();
        let Some(q) = inquiries.find(|q| q.id == id && q.inquiry.pii == *old) else {
            return Ok(false);
        };
        q.inquiry.pii = new.clone();
        Ok(true)
    }
    async fn delete_order(&self, order_id: i64) -> StoreResult<()> {
        let mut s = self.state.borrow_mut();
        s.orders.retain(|o| o.id != order_id);
        s.proofs.retain(|(m, _)| m.order_id != order_id);
        s.messages.retain(|m| m.order_id != order_id);
        s.tokens.retain(|_, (id, _)| *id != order_id);
        s.earlier_invoices.retain(|(id, ..)| *id != order_id);
        Ok(())
    }
    async fn delete_inquiry(&self, id: i64) -> StoreResult<()> {
        self.state.borrow_mut().inquiries.retain(|q| q.id != id);
        Ok(())
    }
    async fn purge(&self, b: &PurgeBefore) -> StoreResult<PurgeReport> {
        let doomed: Vec<i64> = self
            .state
            .borrow()
            .orders
            .iter()
            .filter(|o| {
                let closed = matches!(
                    o.order.status,
                    OrderStatus::Completed | OrderStatus::Cancelled
                );
                (closed && o.updated_at < b.closed_orders) || o.updated_at < b.any_order
            })
            .map(|o| o.id)
            .collect();
        for id in &doomed {
            self.delete_order(*id).await?;
        }
        let mut s = self.state.borrow_mut();
        let q_before = s.inquiries.len();
        s.inquiries.retain(|q| q.updated_at >= b.inquiries);
        let t_before = s.tokens.len();
        s.tokens.retain(|_, (_, exp)| exp.as_str() > b.now.as_str());
        Ok(PurgeReport {
            orders: doomed.len() as u32,
            inquiries: (q_before - s.inquiries.len()) as u32,
            tokens: (t_before - s.tokens.len()) as u32,
        })
    }
    async fn rate_limit_hit(&self, key: &str, window_start: i64) -> StoreResult<u32> {
        let mut s = self.state.borrow_mut();
        let c = s
            .rate_limits
            .entry((key.to_string(), window_start))
            .or_insert(0);
        *c += 1;
        Ok(*c)
    }
    async fn rate_limit_prune(&self, before: i64) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .rate_limits
            .retain(|(_, w), _| *w >= before);
        Ok(())
    }
}

impl AnalyticsMemory {
    fn setting(&self, p: Platform, what: &str) -> Option<String> {
        self.settings.get(&setting_key(p, what)).cloned()
    }

    fn has_figures(&self, p: Platform) -> bool {
        self.daily.keys().any(|(platform, ..)| *platform == p.key())
            || self.posts.iter().any(|(platform, _)| *platform == p)
            || self.audience.iter().any(|(platform, ..)| *platform == p)
    }

    /// Makes a [`ConnectionChange`]. `false`, having changed nothing, when it's outdated.
    fn change(&mut self, c: &ConnectionChange<'_>) -> bool {
        let p = c.platform;
        if self.setting(p, "revision").unwrap_or_default() != c.was {
            return false;
        }
        if c.delete_figures {
            self.daily.retain(|(platform, ..), _| *platform != p.key());
            self.posts.retain(|(platform, _)| *platform != p);
            self.audience.retain(|(platform, ..)| *platform != p);
        }
        if c.account != Change::Keep {
            self.accounts.retain(|a| a.platform != p);
        }
        if let Change::Set(account) = c.account {
            self.accounts.push(account.clone());
        }
        for (what, change) in c.settings() {
            match change {
                Change::Keep => {}
                Change::Set(v) => {
                    self.settings.insert(setting_key(p, what), v.into());
                }
                Change::Remove => {
                    self.settings.remove(&setting_key(p, what));
                }
            }
        }
        true
    }

    /// The account row of `by`, while it's still the connection.
    fn collected(&mut self, by: Collected<'_>) -> Option<&mut AccountRow> {
        if self.setting(by.platform, "sign_in_id").unwrap_or_default() != by.sign_in_id {
            return None;
        }
        self.accounts.iter_mut().find(|a| {
            a.platform == by.platform && a.account_id == by.account_id && a.source == "api"
        })
    }

    fn put_day(&mut self, p: Platform, day: &str, values: &[(String, f64)]) -> Vec<String> {
        let stored: Vec<(&str, f64)> = self
            .daily
            .iter()
            .filter(|((platform, d, _), _)| *platform == p.key() && d == day)
            .map(|((_, _, m), v)| (m.as_str(), *v))
            .collect();
        let removed = superseded(&stored, values);
        for m in &removed {
            self.daily.remove(&(p.key(), day.into(), m.clone()));
        }
        for (m, v) in values {
            self.daily.insert((p.key(), day.into(), m.clone()), *v);
        }
        removed
    }

    fn put_posts(&mut self, platform: Platform, posts: &[PostRow]) {
        for p in posts {
            let mut p = p.clone();
            self.posts.retain(|(pl, old)| {
                let same = *pl == platform && old.post_id == p.post_id;
                if same {
                    for (k, v) in &old.metrics {
                        if !p.metrics.iter().any(|(new, _)| new == k) {
                            p.metrics.push((k.clone(), *v));
                        }
                    }
                }
                !same
            });
            self.posts.push((platform, p));
        }
    }
}

#[async_trait(?Send)]
impl AnalyticsStore for MemoryStore {
    async fn analytics_accounts(&self) -> StoreResult<Vec<AccountRow>> {
        Ok(self.state.borrow().analytics.accounts.clone())
    }
    async fn connection(&self, p: Platform) -> StoreResult<Connection> {
        let s = self.state.borrow();
        let a = &s.analytics;
        Ok(Connection {
            revision: a.setting(p, "revision").unwrap_or_default(),
            account: a.accounts.iter().find(|a| a.platform == p).cloned(),
            sign_in_id: a.setting(p, "sign_in_id").unwrap_or_default(),
            token: a.setting(p, "token"),
            pending: a.setting(p, "pending"),
            figures_of: a.setting(p, "figures_of"),
            has_figures: a.has_figures(p),
        })
    }
    async fn change_connection(&self, c: &ConnectionChange<'_>) -> StoreResult<bool> {
        Ok(self.state.borrow_mut().analytics.change(c))
    }
    async fn set_analytics_sync(
        &self,
        by: Collected<'_>,
        collected_at: Option<&str>,
        error: &str,
    ) -> StoreResult<()> {
        if let Some(a) = self.state.borrow_mut().analytics.collected(by) {
            if let Some(at) = collected_at {
                a.last_sync_at = Some(at.into());
            }
            a.last_error = error.into();
        }
        Ok(())
    }
    async fn store_figures(
        &self,
        by: Collected<'_>,
        figures: &Figures,
        _day: &str,
        _now: &str,
    ) -> StoreResult<bool> {
        let p = by.platform;
        let mut s = self.state.borrow_mut();
        let a = &mut s.analytics;
        let Some(row) = a.collected(by) else {
            return Ok(false);
        };
        if !figures.username.is_empty() {
            row.username = figures.username.clone();
        }
        if !figures.is_empty() && !a.has_figures(p) {
            let revision = a.settings.entry(setting_key(p, "revision")).or_default();
            revision.push_str(FIRST_FIGURES);
        }
        a.audience.retain(|(platform, b, ..)| {
            *platform != p || !figures.audience.iter().any(|(new, ..)| new == b)
        });
        for (b, k, v) in &figures.audience {
            a.audience.push((p, b.clone(), k.clone(), *v));
        }
        for (day, values) in &figures.daily {
            a.put_day(p, day, values);
        }
        a.put_posts(p, &figures.posts);
        Ok(true)
    }
    async fn put_daily(
        &self,
        day: &str,
        values: &[(String, f64)],
        _source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>> {
        let mut s = self.state.borrow_mut();
        let a = &mut s.analytics;
        Ok(a.change(c).then(|| a.put_day(c.platform, day, values)))
    }
    async fn put_daily_rows(
        &self,
        rows: &[(String, String, f64)],
        _source: &str,
        c: &ConnectionChange<'_>,
    ) -> StoreResult<Option<Vec<String>>> {
        let mut s = self.state.borrow_mut();
        let a = &mut s.analytics;
        if !a.change(c) {
            return Ok(None);
        }
        let mut removed: Vec<String> = by_day(rows)
            .iter()
            .flat_map(|(day, values)| a.put_day(c.platform, day, values))
            .collect();
        removed.sort_unstable();
        removed.dedup();
        Ok(Some(removed))
    }
    async fn daily_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<DailyValue>> {
        Ok(self
            .state
            .borrow()
            .analytics
            .daily
            .iter()
            .filter(|((p, d, _), _)| *p == platform.key() && d.as_str() >= from)
            .map(|((_, d, m), v)| DailyValue {
                day: d.clone(),
                metric: m.clone(),
                value: *v,
            })
            .collect())
    }
    async fn put_posts(&self, posts: &[PostRow], c: &ConnectionChange<'_>) -> StoreResult<bool> {
        let mut s = self.state.borrow_mut();
        let changed = s.analytics.change(c);
        if changed {
            s.analytics.put_posts(c.platform, posts);
        }
        Ok(changed)
    }
    async fn posts_since(&self, platform: Platform, from: &str) -> StoreResult<Vec<PostRow>> {
        let mut v: Vec<PostRow> = self
            .state
            .borrow()
            .analytics
            .posts
            .iter()
            .filter(|(pl, p)| *pl == platform && p.posted_at.as_str() >= from)
            .map(|(_, p)| p.clone())
            .collect();
        v.sort_by(|a, b| b.posted_at.cmp(&a.posted_at));
        Ok(v)
    }
    async fn audience(&self, platform: Platform) -> StoreResult<Vec<(String, String, f64)>> {
        Ok(self
            .state
            .borrow()
            .analytics
            .audience
            .iter()
            .filter(|(p, ..)| *p == platform)
            .map(|(_, b, k, v)| (b.clone(), k.clone(), *v))
            .collect())
    }
    async fn analytics_setting(&self, key: &str) -> StoreResult<Option<String>> {
        Ok(self.state.borrow().analytics.settings.get(key).cloned())
    }
    async fn set_analytics_setting(&self, key: &str, value: &str, _now: &str) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .analytics
            .settings
            .insert(key.into(), value.into());
        Ok(())
    }
    async fn replace_analytics_setting(
        &self,
        key: &str,
        old: &str,
        new: &str,
        _now: &str,
    ) -> StoreResult<bool> {
        let mut state = self.state.borrow_mut();
        match state.analytics.settings.get_mut(key) {
            Some(v) if v == old => {
                *v = new.into();
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    async fn consume_analytics_setting(&self, key: &str, value: &str) -> StoreResult<bool> {
        let mut s = self.state.borrow_mut();
        if s.analytics.settings.get(key).is_some_and(|v| v == value) {
            s.analytics.settings.remove(key);
            Ok(true)
        } else {
            Ok(false)
        }
    }
    async fn delete_analytics_setting(&self, key: &str) -> StoreResult<()> {
        self.state.borrow_mut().analytics.settings.remove(key);
        Ok(())
    }
}
