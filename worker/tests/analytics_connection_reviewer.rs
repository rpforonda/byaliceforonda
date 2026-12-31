//! Independent tests of connection and collection boundaries. All rows are synthetic.
use orders::analytics::Platform;
use worker_api::analytics::store::{
    AccountRow, AnalyticsStore, Change, Collected, ConnectionChange, Figures, PostRow, SignIn,
};
use worker_api::memory::MemoryStore;

const IG: Platform = Platform::Instagram;
const TT: Platform = Platform::Tiktok;
const AT: &str = "2026-12-31T10:00:00Z";
const DAY: &str = "2026-12-31";

fn account(p: Platform, id: &str) -> AccountRow {
    AccountRow {
        platform: p,
        account_id: id.into(),
        username: format!("name-{id}"),
        source: "api".into(),
        connected_at: AT.into(),
        last_sync_at: None,
        last_error: String::new(),
    }
}

fn connect<'a>(
    a: &'a AccountRow,
    was: &'a str,
    revision: &'a str,
    id: &'a str,
    token: &'a str,
) -> ConnectionChange<'a> {
    ConnectionChange {
        account: Change::Set(a),
        sign_in: Change::Set(SignIn { id, token }),
        pending: Change::Remove,
        figures_of: Change::Remove,
        ..ConnectionChange::new(a.platform, was, revision, AT)
    }
}

fn by<'a>(a: &'a AccountRow, id: &'a str) -> Collected<'a> {
    Collected {
        platform: a.platform,
        account_id: &a.account_id,
        sign_in_id: id,
    }
}

fn post(metrics: &[(&str, f64)]) -> PostRow {
    PostRow {
        post_id: "post-1".into(),
        kind: "video".into(),
        posted_at: DAY.into(),
        permalink: String::new(),
        caption: String::new(),
        metrics: metrics.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
    }
}

fn all_figures() -> Figures {
    Figures {
        username: "from-a".into(),
        daily: vec![(DAY.into(), vec![("followers".into(), 31.0)])],
        posts: vec![post(&[("reach", 17.0), ("likes", 4.0)])],
        audience: vec![
            ("age".into(), "18-24".into(), 8.0),
            ("city".into(), "A".into(), 3.0),
        ],
    }
}

#[tokio::test]
async fn stale_connect_and_disconnect_do_not_split_account_or_sign_in() {
    let store = MemoryStore::new();
    let a = account(IG, "A");
    let b = account(IG, "B");
    let first = connect(&a, "", "r-a", "s-a", "token-a");
    let other = connect(&b, "", "r-b", "s-b", "token-b");
    assert!(store.change_connection(&first).await.unwrap());
    let snapshot = store.connection(IG).await.unwrap();
    assert_eq!(snapshot.account.as_ref(), Some(&a));
    assert_eq!(snapshot.token.as_deref(), Some("token-a"));
    assert_eq!(snapshot.sign_in_id, "s-a");
    assert!(!store.change_connection(&other).await.unwrap());
    let stale_disconnect = ConnectionChange {
        account: Change::Remove,
        sign_in: Change::Remove,
        pending: Change::Remove,
        ..ConnectionChange::new(IG, "", "r-d", AT)
    };
    assert!(!store.change_connection(&stale_disconnect).await.unwrap());
    assert_eq!(store.connection(IG).await.unwrap(), snapshot);

    let disconnect = ConnectionChange {
        was: &snapshot.revision,
        ..stale_disconnect
    };
    assert!(store.change_connection(&disconnect).await.unwrap());
    let empty = store.connection(IG).await.unwrap();
    assert_eq!(empty.account, None);
    assert_eq!(empty.token, None);
    assert!(empty.sign_in_id.is_empty());
    assert!(!store.change_connection(&other).await.unwrap());
    assert_eq!(store.connection(IG).await.unwrap(), empty);
}

#[tokio::test]
async fn old_collection_cannot_publish_after_same_second_reconnect() {
    let store = MemoryStore::new();
    let a = account(IG, "A");
    assert!(
        store
            .change_connection(&connect(&a, "", "r1", "s1", "t1"))
            .await
            .unwrap()
    );
    assert!(
        store
            .change_connection(&connect(&a, "r1", "r2", "s2", "t2"))
            .await
            .unwrap()
    );
    let before = store.connection(IG).await.unwrap();
    assert!(
        !store
            .store_figures(by(&a, "s1"), &all_figures(), DAY, AT)
            .await
            .unwrap()
    );
    store
        .set_analytics_sync(by(&a, "s1"), Some(AT), "stale error")
        .await
        .unwrap();
    assert_eq!(store.connection(IG).await.unwrap(), before);
    assert!(store.daily_since(IG, "").await.unwrap().is_empty());
    assert!(store.posts_since(IG, "").await.unwrap().is_empty());
    assert!(store.audience(IG).await.unwrap().is_empty());

    assert!(
        store
            .store_figures(by(&a, "s2"), &all_figures(), DAY, AT)
            .await
            .unwrap()
    );
    store
        .set_analytics_sync(by(&a, "s2"), Some(AT), "")
        .await
        .unwrap();
    let row = store.connection(IG).await.unwrap().account.unwrap();
    assert_eq!(row.last_sync_at.as_deref(), Some(AT));
    store
        .set_analytics_sync(by(&a, "s2"), None, "collection failed")
        .await
        .unwrap();
    let row = store.connection(IG).await.unwrap().account.unwrap();
    assert_eq!(row.last_sync_at.as_deref(), Some(AT));
    assert_eq!(row.last_error, "collection failed");
}

#[tokio::test]
async fn partial_collection_keeps_absent_post_metrics_and_other_breakdowns() {
    let store = MemoryStore::new();
    let a = account(IG, "A");
    assert!(
        store
            .change_connection(&connect(&a, "", "r1", "s1", "t1"))
            .await
            .unwrap()
    );
    assert!(
        store
            .store_figures(by(&a, "s1"), &all_figures(), DAY, AT)
            .await
            .unwrap()
    );
    let partial = Figures {
        posts: vec![post(&[("likes", 9.0)])],
        audience: vec![("age".into(), "25-34".into(), 12.0)],
        ..Figures::default()
    };
    assert!(
        store
            .store_figures(by(&a, "s1"), &partial, DAY, AT)
            .await
            .unwrap()
    );
    let posts = store.posts_since(IG, "").await.unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(
        posts[0]
            .metrics
            .iter()
            .find(|(k, _)| k == "reach")
            .unwrap()
            .1,
        17.0
    );
    assert_eq!(
        posts[0]
            .metrics
            .iter()
            .find(|(k, _)| k == "likes")
            .unwrap()
            .1,
        9.0
    );
    let audience = store.audience(IG).await.unwrap();
    assert_eq!(audience.len(), 2);
    assert!(audience.contains(&("age".into(), "25-34".into(), 12.0)));
    assert!(audience.contains(&("city".into(), "A".into(), 3.0)));
    assert_eq!(store.daily_since(IG, "").await.unwrap().len(), 1);
}

#[tokio::test]
async fn stale_keep_switch_and_import_leave_new_proposal_and_other_platform_intact() {
    let store = MemoryStore::new();
    let a = account(IG, "A");
    let b = account(IG, "B");
    let t = account(TT, "T");
    assert!(
        store
            .change_connection(&connect(&a, "", "ra", "sa", "ta"))
            .await
            .unwrap()
    );
    assert!(
        store
            .change_connection(&connect(&t, "", "rt", "st", "tt"))
            .await
            .unwrap()
    );
    assert!(
        store
            .store_figures(by(&a, "sa"), &all_figures(), DAY, AT)
            .await
            .unwrap()
    );
    assert!(
        store
            .store_figures(by(&t, "st"), &all_figures(), DAY, AT)
            .await
            .unwrap()
    );
    let with_figures = store.connection(IG).await.unwrap().revision;
    let hold_b = ConnectionChange {
        pending: Change::Set("proposal-b"),
        ..ConnectionChange::new(IG, &with_figures, "rb", AT)
    };
    assert!(store.change_connection(&hold_b).await.unwrap());
    let hold_c = ConnectionChange {
        pending: Change::Set("proposal-c"),
        ..ConnectionChange::new(IG, "rb", "rc", AT)
    };
    assert!(store.change_connection(&hold_c).await.unwrap());
    let before = store.connection(IG).await.unwrap();
    let other = store.connection(TT).await.unwrap();
    let stale_keep = ConnectionChange {
        pending: Change::Remove,
        ..ConnectionChange::new(IG, "rb", "keep-b", AT)
    };
    let stale_switch = ConnectionChange {
        delete_figures: true,
        ..connect(&b, "rb", "switch-b", "sb", "tb")
    };
    assert!(!store.change_connection(&stale_keep).await.unwrap());
    assert!(!store.change_connection(&stale_switch).await.unwrap());
    let stale_import = ConnectionChange::new(IG, "rb", "import-b", AT);
    assert!(
        store
            .put_daily(DAY, &[("followers".into(), 999.0)], "import", &stale_import)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(store.connection(IG).await.unwrap(), before);
    assert_eq!(store.connection(TT).await.unwrap(), other);
    assert_eq!(store.daily_since(IG, "").await.unwrap()[0].value, 31.0);
    assert_eq!(store.posts_since(IG, "").await.unwrap().len(), 1);
    assert_eq!(store.audience(IG).await.unwrap().len(), 2);
    let c = account(IG, "C");
    let fresh = ConnectionChange {
        delete_figures: true,
        ..connect(&c, "rc", "switch-c", "sc", "tc")
    };
    assert!(store.change_connection(&fresh).await.unwrap());
    let switched = store.connection(IG).await.unwrap();
    assert_eq!(switched.account.as_ref(), Some(&c));
    assert_eq!(switched.pending, None);
    assert!(!switched.has_figures);
    assert_eq!(store.connection(TT).await.unwrap(), other);
    assert_eq!(store.daily_since(TT, "").await.unwrap().len(), 1);
    assert_eq!(store.posts_since(TT, "").await.unwrap().len(), 1);
    assert_eq!(store.audience(TT).await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_first_collection_invalidates_another_accounts_empty_figures_decision() {
    let cases = [
        Figures {
            daily: all_figures().daily,
            ..Figures::default()
        },
        Figures {
            posts: all_figures().posts,
            ..Figures::default()
        },
        Figures {
            audience: all_figures().audience,
            ..Figures::default()
        },
    ];
    for figures in cases {
        let store = MemoryStore::new();
        let a = account(IG, "A");
        let b = account(IG, "B");
        assert!(
            store
                .change_connection(&connect(&a, "", "ra", "sa", "ta"))
                .await
                .unwrap()
        );
        let read = store.connection(IG).await.unwrap();
        assert!(!read.has_figures);
        let stale_empty = connect(&b, &read.revision, "rb", "sb", "tb");
        assert!(
            store
                .store_figures(by(&a, "sa"), &figures, DAY, AT)
                .await
                .unwrap()
        );
        let before = store.connection(IG).await.unwrap();
        assert!(before.has_figures);
        // B's prior no-figures observation is no longer valid. The caller must
        // re-read and ask the administrator rather than making B own A's rows.
        assert!(!store.change_connection(&stale_empty).await.unwrap());
        assert_eq!(store.connection(IG).await.unwrap(), before);
    }
}
