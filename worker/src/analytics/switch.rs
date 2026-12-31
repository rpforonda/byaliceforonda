//! Connecting another account of a platform that already has stored figures. The two must never
//! mix, so the new sign-in is held until the admin says whether it replaces the old figures.

use super::*;
use serde::{Deserialize, Serialize};

/// An account at its platform. Either part can be empty when the platform or an upload didn't
/// give it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Identity {
    pub(super) id: String,
    pub(super) username: String,
}

impl Identity {
    fn of(a: &AccountRow) -> Self {
        Identity {
            id: a.account_id.clone(),
            username: a.username.clone(),
        }
    }

    /// Whether these are two accounts, as far as both are known: by id, which outlives a new
    /// username, and otherwise by username.
    fn differs_from(&self, other: &Identity) -> bool {
        if !self.id.is_empty() && !other.id.is_empty() {
            return self.id != other.id;
        }
        !self.username.is_empty()
            && !other.username.is_empty()
            && !self.username.eq_ignore_ascii_case(&other.username)
    }
}

/// A sign-in that waits for the admin's decision, as stored (encrypted) under "pending".
#[derive(Serialize, Deserialize)]
struct Held {
    /// Random, new for each sign-in. See [`AccountSwitch::proposal`].
    proposal: String,
    account: Identity,
    token: serde_json::Value,
}

/// Whose figures are stored for this platform. A disconnected account stays the owner, also when
/// uploads come after it.
async fn owner(store: &dyn AnalyticsStore, p: Platform) -> StoreResult<Option<Identity>> {
    let row = store
        .analytics_accounts()
        .await?
        .into_iter()
        .find(|a| a.platform == p)
        .map(|a| Identity::of(&a));
    if row.as_ref().is_some_and(|r| !r.id.is_empty()) {
        return Ok(row);
    }
    let disconnected = store
        .analytics_setting(&key(p, "figures_of"))
        .await?
        .and_then(|v| serde_json::from_str(&v).ok());
    Ok(disconnected.or(row))
}

async fn has_figures(store: &dyn AnalyticsStore, p: Platform) -> StoreResult<bool> {
    Ok(!store.daily_since(p, "").await?.is_empty()
        || !store.posts_since(p, "").await?.is_empty()
        || !store.audience(p).await?.is_empty())
}

/// Whether the platform's stored figures belong to another account than this one.
pub(super) async fn figures_are_anothers(
    store: &dyn AnalyticsStore,
    p: Platform,
    account: &Identity,
) -> StoreResult<bool> {
    let another = owner(store, p)
        .await?
        .is_some_and(|o| o.differs_from(account));
    Ok(another && has_figures(store, p).await?)
}

/// Keeps a new sign-in aside, replacing one that waited before it. What's connected stays.
pub(super) async fn hold(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    p: Platform,
    account: Identity,
    token: serde_json::Value,
) -> Result<(), String> {
    let proposal = crypto::hex(&crypto::random_bytes::<16>().map_err(|e| e.to_string())?);
    let held = serde_json::to_value(Held {
        proposal,
        account,
        token,
    })
    .map_err(|e| e.to_string())?;
    store
        .set_analytics_setting(&key(p, "pending"), &encrypt_secret(ctx, &held)?, &ctx.now())
        .await
        .map_err(|e| e.to_string())
}

/// The waiting sign-in: as stored, and decrypted.
async fn held(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    p: Platform,
) -> Result<Option<(String, Held)>, String> {
    let Some((stored, value)) = load_secret(ctx, store, &key(p, "pending")).await? else {
        return Ok(None);
    };
    let held = serde_json::from_value(value).map_err(|e| e.to_string())?;
    Ok(Some((stored, held)))
}

/// What the admin page asks about, if a sign-in waits.
pub(super) async fn question(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    p: Platform,
) -> R<Option<AccountSwitch>> {
    let Some((_, held)) = held(ctx, store, p)
        .await
        .map_err(|e| internal("waiting sign-in", e))?
    else {
        return Ok(None);
    };
    let from = owner(store, p).await.map_err(store_err)?;
    Ok(Some(AccountSwitch {
        from: from.map(|o| o.username).unwrap_or_default(),
        to: held.account.username,
        proposal: held.proposal,
    }))
}

/// The waiting sign-in that the admin's answer is about. 409 when it's gone, or another one took
/// its place since the page asked.
async fn answered(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    req: &ApiRequest,
    p: Platform,
) -> R<(String, Held)> {
    let answer: SwitchAnswer = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the answer. Reload the page."))?;
    held(ctx, store, p)
        .await
        .map_err(|e| internal("waiting sign-in", e))?
        .filter(|(_, held)| held.proposal == answer.proposal)
        .ok_or_else(settled)
}

fn settled() -> ApiResponse {
    error(
        409,
        "This question was settled or changed in the meantime. Nothing was done. Reload the page \
         and check it first.",
    )
}

/// Forgets the platform's sign-ins. The figures stay, and so does whose they are.
pub(super) async fn disconnect(ctx: &Ctx<'_>, store: &dyn AnalyticsStore, p: Platform) -> R<()> {
    if let Some(owner) = owner(store, p).await.map_err(store_err)? {
        let owner = serde_json::to_string(&owner).map_err(|e| internal("json", e))?;
        store
            .set_analytics_setting(&key(p, "figures_of"), &owner, &ctx.now())
            .await
            .map_err(store_err)?;
    }
    store.delete_analytics_account(p).await.map_err(store_err)?;
    for what in ["token", "pending"] {
        store
            .delete_analytics_setting(&key(p, what))
            .await
            .map_err(store_err)?;
    }
    Ok(())
}

/// The admin keeps the stored figures: the waiting sign-in is forgotten.
pub(super) async fn cancel(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    req: &ApiRequest,
    p: Platform,
) -> R<()> {
    let (stored, _) = answered(ctx, store, req, p).await?;
    let forgotten = store
        .consume_analytics_setting(&key(p, "pending"), &stored)
        .await
        .map_err(store_err)?;
    if forgotten { Ok(()) } else { Err(settled()) }
}

/// The admin switches: the stored figures go, the waiting account is connected, and its first
/// figures are collected.
pub(super) async fn confirm(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    req: &ApiRequest,
    p: Platform,
) -> R<()> {
    let (stored, held) = answered(ctx, store, req, p).await?;
    let token = encrypt_secret(ctx, &held.token).map_err(|e| internal("sign-in", e))?;
    let account = AccountRow {
        platform: p,
        account_id: held.account.id,
        username: held.account.username,
        source: "api".into(),
        connected_at: ctx.now(),
        last_sync_at: None,
        last_error: String::new(),
    };
    let switched = store
        .switch_analytics_account(&SwitchWrite {
            account: &account,
            held: (&key(p, "pending"), &stored),
            token: (&key(p, "token"), &token),
            owner_key: &key(p, "figures_of"),
            now: &ctx.now(),
        })
        .await
        .map_err(store_err)?;
    if !switched {
        return Err(settled());
    }
    sync_account(ctx, store, &account).await;
    Ok(())
}
