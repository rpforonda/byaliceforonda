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

/// Whose figures are stored. A disconnected account stays the owner, also when uploads come after
/// it.
fn owner(stored: &Connection) -> Option<Identity> {
    let row = stored.account.as_ref().map(Identity::of);
    if row.as_ref().is_some_and(|r| !r.id.is_empty()) {
        return row;
    }
    let disconnected = stored
        .figures_of
        .as_deref()
        .and_then(|v| serde_json::from_str(v).ok());
    disconnected.or(row)
}

/// Whether the stored figures belong to another account than this one.
pub(super) fn figures_are_anothers(stored: &Connection, account: &AccountRow) -> bool {
    stored.has_figures && owner(stored).is_some_and(|o| o.differs_from(&Identity::of(account)))
}

/// Keeps a new sign-in aside, replacing one that waited before it. What's connected stays.
/// `false` when the connection changed since `stored` was read, or `attempt` isn't the current
/// sign-in attempt any more.
pub(super) async fn hold(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    stored: &Connection,
    account: &AccountRow,
    token: &str,
    attempt: &str,
) -> Result<bool, String> {
    let held = serde_json::to_value(Held {
        proposal: random_id()?,
        account: Identity::of(account),
        token: decrypt_secret(ctx, token)?,
    })
    .map_err(|e| e.to_string())?;
    store
        .change_connection(&ConnectionChange {
            pending: Change::Set(&encrypt_secret(ctx, &held)?),
            attempt: Some(attempt),
            oauth_state: Change::Remove,
            connect_error: Change::Remove,
            ..ConnectionChange::new(
                account.platform,
                &stored.revision,
                &random_id()?,
                &ctx.now(),
            )
        })
        .await
        .map_err(|e| e.to_string())
}

/// The waiting sign-in, decrypted.
fn held(ctx: &Ctx<'_>, stored: &Connection) -> R<Option<Held>> {
    let Some(pending) = &stored.pending else {
        return Ok(None);
    };
    let held = decrypt_secret(ctx, pending)
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
        .map_err(|e| internal("waiting sign-in", e))?;
    Ok(Some(held))
}

/// What the admin page asks about, if a sign-in waits.
pub(super) async fn question(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    p: Platform,
) -> R<Option<AccountSwitch>> {
    let stored = store.connection(p).await.map_err(store_err)?;
    Ok(held(ctx, &stored)?.map(|held| AccountSwitch {
        from: owner(&stored).map(|o| o.username).unwrap_or_default(),
        to: held.account.username,
        proposal: held.proposal,
    }))
}

/// The connection as it stands, with the waiting sign-in that the admin's answer is about. 409
/// when it's gone, or another one took its place since the page asked.
async fn answered(
    ctx: &Ctx<'_>,
    store: &dyn AnalyticsStore,
    req: &ApiRequest,
    p: Platform,
) -> R<(Connection, Held)> {
    let answer: SwitchAnswer = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the answer. Reload the page."))?;
    let stored = store.connection(p).await.map_err(store_err)?;
    let held = held(ctx, &stored)?
        .filter(|held| held.proposal == answer.proposal)
        .ok_or_else(settled)?;
    Ok((stored, held))
}

fn settled() -> ApiResponse {
    error(
        409,
        "This question was settled or changed in the meantime. Nothing was done. Reload the page \
         and check it first.",
    )
}

/// Forgets the platform's sign-ins, also one that is under way. The figures stay, and so does
/// whose they are.
pub(super) async fn disconnect(ctx: &Ctx<'_>, store: &dyn AnalyticsStore, p: Platform) -> R<()> {
    for _ in 0..CHANGE_TRIES {
        let stored = store.connection(p).await.map_err(store_err)?;
        let owner = owner(&stored)
            .map(|o| serde_json::to_string(&o))
            .transpose()
            .map_err(|e| internal("json", e))?;
        let (revision, now) = (new_id()?, ctx.now());
        let change = ConnectionChange {
            account: Change::Remove,
            sign_in: Change::Remove,
            pending: Change::Remove,
            figures_of: owner.as_deref().map_or(Change::Keep, Change::Set),
            oauth_state: Change::Remove,
            ..ConnectionChange::new(p, &stored.revision, &revision, &now)
        };
        if store.change_connection(&change).await.map_err(store_err)? {
            return Ok(());
        }
    }
    Err(settled())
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
        .change_connection(&ConnectionChange {
            pending: Change::Remove,
            ..ConnectionChange::new(p, &stored.revision, &new_id()?, &ctx.now())
        })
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
        .change_connection(&ConnectionChange {
            account: Change::Set(&account),
            sign_in: Change::Set(SignIn {
                id: &new_id()?,
                token: &token,
            }),
            pending: Change::Remove,
            figures_of: Change::Remove,
            delete_figures: true,
            ..ConnectionChange::new(p, &stored.revision, &new_id()?, &ctx.now())
        })
        .await
        .map_err(store_err)?;
    if !switched {
        return Err(settled());
    }
    sync_platform(ctx, store, p).await;
    Ok(())
}
