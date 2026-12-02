//! In-memory [`Store`] for tests and native runs. Mirrors the D1 schema's behaviour (unique
//! order numbers, newest-first lists).

use crate::store::*;
use async_trait::async_trait;
use orders::api::{InquiryStatus, OrderStatus, ProofState};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default, Debug)]
pub struct MemoryState {
    pub orders: Vec<OrderRow>,
    /// token hash → order id
    pub tokens: HashMap<String, i64>,
    pub proofs: Vec<(ProofMeta, Vec<u8>)>,
    pub messages: Vec<MessageRow>,
    pub inquiries: Vec<InquiryRow>,
    pub rate_limits: HashMap<(String, i64), u32>,
    next_id: i64,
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
    async fn order_by_token_hash(&self, h: &str) -> StoreResult<Option<OrderRow>> {
        let s = self.state.borrow();
        Ok(s.tokens
            .get(h)
            .and_then(|id| s.orders.iter().find(|o| o.id == *id))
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
    async fn set_order_status(&self, id: i64, status: OrderStatus, now: &str) -> StoreResult<()> {
        self.with_order(id, |o| {
            o.order.status = status;
            o.updated_at = now.into();
        })
    }
    async fn set_admin_notes(&self, id: i64, enc: &str, now: &str) -> StoreResult<()> {
        self.with_order(id, |o| {
            o.order.pii.admin_notes_enc = enc.into();
            o.updated_at = now.into();
        })
    }
    async fn set_order_pii(&self, id: i64, pii: &OrderPii) -> StoreResult<()> {
        self.with_order(id, |o| o.order.pii = pii.clone())
    }
    async fn insert_token(&self, order_id: i64, h: &str, _now: &str) -> StoreResult<()> {
        self.state
            .borrow_mut()
            .tokens
            .insert(h.to_string(), order_id);
        Ok(())
    }
    async fn insert_proof(&self, meta: &ProofMeta, data: &[u8]) -> StoreResult<i64> {
        let id = self.next_id();
        let mut m = meta.clone();
        m.id = id;
        self.state.borrow_mut().proofs.push((m, data.to_vec()));
        Ok(id)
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
    async fn set_proof_state(&self, id: i64, state: ProofState) -> StoreResult<()> {
        if let Some((m, _)) = self
            .state
            .borrow_mut()
            .proofs
            .iter_mut()
            .find(|(m, _)| m.id == id)
        {
            m.state = state;
        }
        Ok(())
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
    async fn set_inquiry_pii(&self, id: i64, pii: &InquiryPii) -> StoreResult<()> {
        self.with_inquiry(id, |q| q.inquiry.pii = pii.clone())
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
