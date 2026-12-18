//! Transaksi ambient berbasis `tokio::task_local!`, hook `TxScope` (`on_commit` / `on_rollback`),
//! serta telemetri query dev-only (`#[cfg(debug_assertions)]`).

use crate::connection::DatabasePool;
use crate::transaction::Transaction;
use futures::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};

/// Hook callback yang dijalankan saat transaksi commit (FIFO) atau rollback (LIFO).
pub type TxHook = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct TxScopeFrame {
    on_commit: Vec<TxHook>,
    on_rollback: Vec<TxHook>,
}

#[derive(Clone)]
struct ActiveTx {
    tx: Transaction,
    depth: usize,
    frames: Arc<Mutex<Vec<TxScopeFrame>>>,
}

tokio::task_local! {
    static AMBIENT_TX: ActiveTx;
}

/// Kembalikan transaksi ambient aktif pada task saat ini jika ada.
pub fn current_tx() -> Option<Transaction> {
    AMBIENT_TX.try_with(|a| a.tx.clone()).ok()
}

/// Pada mode debug (`#[cfg(debug_assertions)]`), keluarkan `tracing::warn!` bila method tulis
/// menerima `&DatabasePool` eksplisit saat `current_tx()` sedang aktif di task yang sama.
#[inline]
pub fn warn_if_ambient_tx_write(method: &str) {
    #[cfg(debug_assertions)]
    {
        if current_tx().is_some() {
            tracing::warn!(
                method,
                "Method tulis dipanggil dengan &DatabasePool saat transaksi ambient aktif; dialihkan ke current_tx() untuk mencegah auto-commit/lock"
            );
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = method;
}

fn run_hook_isolated(hook: TxHook, phase: &'static str) {
    if let Err(payload) = std::panic::catch_unwind(AssertUnwindSafe(hook)) {
        let msg = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic tanpa pesan");
        tracing::error!(phase, panic = msg, "TxScope hook mengalami panic");
    }
}

fn run_hooks_fifo(hooks: Vec<TxHook>, phase: &'static str) {
    for hook in hooks {
        run_hook_isolated(hook, phase);
    }
}

fn run_hooks_lifo(hooks: Vec<TxHook>, phase: &'static str) {
    for hook in hooks.into_iter().rev() {
        run_hook_isolated(hook, phase);
    }
}

/// Daftarkan callback yang berjalan setelah transaksi terluar berhasil `commit` (urutan FIFO).
///
/// Jika dipanggil di luar transaksi ambient (fallback non-transaksional), `f` langsung
/// dieksekusi dengan isolasi `catch_unwind`.
pub fn tx_on_commit(f: impl FnOnce() + Send + 'static) {
    let mut opt = Some(Box::new(f) as TxHook);
    let _ = AMBIENT_TX.try_with(|active| {
        if let Ok(mut frames) = active.frames.lock() {
            if let Some(top) = frames.last_mut() {
                if let Some(hook) = opt.take() {
                    top.on_commit.push(hook);
                }
            }
        }
    });
    if let Some(fallback) = opt {
        run_hook_isolated(fallback, "tx_on_commit_fallback");
    }
}

/// Daftarkan callback yang berjalan setelah transaksi ambient/savepoint mengalami `rollback` (urutan LIFO).
///
/// Jika dipanggil di luar transaksi ambient (fallback non-transaksional), hook diabaikan karena
/// tidak ada transaksi aktif untuk di-rollback.
pub fn tx_on_rollback(f: impl FnOnce() + Send + 'static) {
    let hook: TxHook = Box::new(f);
    let _ = AMBIENT_TX.try_with(|active| {
        if let Ok(mut frames) = active.frames.lock() {
            if let Some(top) = frames.last_mut() {
                top.on_rollback.push(hook);
            }
        }
    });
}

/// Jalankan closure async di dalam transaksi ambient dengan dukungan savepoint bersarang dan `TxScope` hooks.
pub async fn run_transactional_on<T, E, F, Fut>(pool: &DatabasePool, f: F) -> Result<T, E>
where
    E: From<sqlx::Error>,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    if let Ok(active) = AMBIENT_TX.try_with(Clone::clone) {
        let next_depth = active.depth + 1;
        let sp_name = format!("pakem_{}", next_depth);
        active.tx.savepoint(&sp_name).await.map_err(E::from)?;

        if let Ok(mut frames) = active.frames.lock() {
            frames.push(TxScopeFrame::default());
        }

        let scoped = AssertUnwindSafe(AMBIENT_TX.scope(
            ActiveTx {
                tx: active.tx.clone(),
                depth: next_depth,
                frames: active.frames.clone(),
            },
            f(),
        ))
        .catch_unwind()
        .await;

        match scoped {
            Ok(Ok(val)) => {
                // Savepoint commit: buang on_rollback, promosikan on_commit ke parent frame.
                if let Ok(mut frames) = active.frames.lock() {
                    if let Some(mut child) = frames.pop() {
                        drop(child.on_rollback);
                        if let Some(parent) = frames.last_mut() {
                            parent.on_commit.append(&mut child.on_commit);
                        }
                    }
                }
                Ok(val)
            }
            Ok(Err(err)) => {
                let _ = active.tx.rollback_to(&sp_name).await;
                let rollback_hooks = active
                    .frames
                    .lock()
                    .ok()
                    .and_then(|mut f| f.pop())
                    .map(|child| {
                        drop(child.on_commit);
                        child.on_rollback
                    })
                    .unwrap_or_default();
                run_hooks_lifo(rollback_hooks, "savepoint_rollback");
                Err(err)
            }
            Err(payload) => {
                let _ = active.tx.rollback_to(&sp_name).await;
                let rollback_hooks = active
                    .frames
                    .lock()
                    .ok()
                    .and_then(|mut f| f.pop())
                    .map(|child| {
                        drop(child.on_commit);
                        child.on_rollback
                    })
                    .unwrap_or_default();
                run_hooks_lifo(rollback_hooks, "savepoint_panic_rollback");
                std::panic::resume_unwind(payload);
            }
        }
    } else {
        let tx = pool.begin_transaction().await.map_err(E::from)?;
        let frames = Arc::new(Mutex::new(vec![TxScopeFrame::default()]));

        let scoped = AssertUnwindSafe(AMBIENT_TX.scope(
            ActiveTx {
                tx: tx.clone(),
                depth: 0,
                frames: frames.clone(),
            },
            f(),
        ))
        .catch_unwind()
        .await;

        match scoped {
            Ok(Ok(val)) => {
                // Outermost commit: lepaskan transaksi DB terlebih dahulu, baru jalankan on_commit FIFO.
                tx.commit().await.map_err(E::from)?;
                let commit_hooks = frames
                    .lock()
                    .ok()
                    .map(|mut f| {
                        let mut all = Vec::new();
                        for mut frame in f.drain(..) {
                            drop(frame.on_rollback);
                            all.append(&mut frame.on_commit);
                        }
                        all
                    })
                    .unwrap_or_default();
                run_hooks_fifo(commit_hooks, "outer_commit");
                Ok(val)
            }
            Ok(Err(err)) => {
                let _ = tx.rollback().await;
                let rollback_hooks = frames
                    .lock()
                    .ok()
                    .map(|mut f| {
                        let mut all = Vec::new();
                        for mut frame in f.drain(..) {
                            drop(frame.on_commit);
                            all.append(&mut frame.on_rollback);
                        }
                        all
                    })
                    .unwrap_or_default();
                run_hooks_lifo(rollback_hooks, "outer_rollback");
                Err(err)
            }
            Err(payload) => {
                let _ = tx.rollback().await;
                let rollback_hooks = frames
                    .lock()
                    .ok()
                    .map(|mut f| {
                        let mut all = Vec::new();
                        for mut frame in f.drain(..) {
                            drop(frame.on_commit);
                            all.append(&mut frame.on_rollback);
                        }
                        all
                    })
                    .unwrap_or_default();
                run_hooks_lifo(rollback_hooks, "outer_panic_rollback");
                std::panic::resume_unwind(payload);
            }
        }
    }
}

// =========================================================================
// 📊 Dev-Only Query Telemetry (#[cfg(debug_assertions)])
// =========================================================================

#[cfg(debug_assertions)]
mod telemetry_impl {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::time::Duration;

    #[derive(Debug, Default, Clone)]
    pub struct QueryTelemetry {
        pub query_count: usize,
        pub total_duration: Duration,
        pub shape_counts: HashMap<String, usize>,
    }

    tokio::task_local! {
        static REQUEST_TELEMETRY: RefCell<QueryTelemetry>;
    }

    pub fn normalize_sql_shape(sql: &str) -> String {
        let mut out = String::with_capacity(sql.len());
        let mut chars = sql.chars().peekable();
        let mut in_single = false;
        while let Some(c) = chars.next() {
            if c == '\'' {
                if !in_single {
                    out.push('?');
                }
                in_single = !in_single;
                continue;
            }
            if in_single {
                continue;
            }
            if c == '$' || (c == '@' && matches!(chars.peek(), Some('p') | Some('P'))) {
                if c == '@' {
                    chars.next();
                }
                while matches!(chars.peek(), Some(d) if d.is_ascii_digit()) {
                    chars.next();
                }
                out.push('?');
            } else if c.is_whitespace() {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push(c);
            }
        }
        out.trim().to_string()
    }

    pub fn record_query_telemetry(sql: &str, elapsed: Duration) {
        let _ = REQUEST_TELEMETRY.try_with(|cell| {
            let mut st = cell.borrow_mut();
            st.query_count += 1;
            st.total_duration += elapsed;
            let shape = normalize_sql_shape(sql);
            let entry = st.shape_counts.entry(shape.clone()).or_insert(0);
            *entry += 1;
            if *entry == 6 {
                tracing::warn!(
                    count = *entry,
                    shape = %shape,
                    "Kemungkinan N+1 query terdeteksi (>5 eksekusi bentuk SQL yang sama dalam satu request)"
                );
            }
        });
    }

    pub async fn scope_query_telemetry<T, F: Future<Output = T>>(
        fut: F,
    ) -> (T, QueryTelemetry) {
        REQUEST_TELEMETRY
            .scope(RefCell::new(QueryTelemetry::default()), async move {
                let res = fut.await;
                let snap = REQUEST_TELEMETRY
                    .try_with(|cell| cell.borrow().clone())
                    .unwrap_or_default();
                (res, snap)
            })
            .await
    }
}

#[cfg(debug_assertions)]
pub use telemetry_impl::{
    QueryTelemetry, normalize_sql_shape, record_query_telemetry, scope_query_telemetry,
};

#[cfg(not(debug_assertions))]
#[inline]
pub fn record_query_telemetry(_sql: &str, _elapsed: std::time::Duration) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_tx_scope_nested_savepoint_commit_then_outer_rollback() {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));

        let ev = events.clone();
        let res: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
            let ev_outer_rb1 = ev.clone();
            tx_on_commit({
                let ev = ev.clone();
                move || ev.lock().unwrap().push("outer_commit")
            });
            tx_on_rollback(move || ev_outer_rb1.lock().unwrap().push("outer_rb_1"));

            let ev_inner = ev.clone();
            let _: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
                tx_on_commit({
                    let ev = ev_inner.clone();
                    move || ev.lock().unwrap().push("inner_commit_should_not_fire")
                });
                tx_on_rollback({
                    let ev = ev_inner.clone();
                    move || ev.lock().unwrap().push("inner_rb_should_be_dropped")
                });
                Ok(())
            })
            .await;

            let ev_outer_rb2 = ev.clone();
            tx_on_rollback(move || ev_outer_rb2.lock().unwrap().push("outer_rb_2"));
            Err(sqlx::Error::RowNotFound)
        })
        .await;

        assert!(res.is_err());
        assert_eq!(*events.lock().unwrap(), vec!["outer_rb_2", "outer_rb_1"]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_tx_scope_savepoint_rollback_then_outer_commit_and_panic_isolation() {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));

        let ev = events.clone();
        let res: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
            tx_on_commit({
                let ev = ev.clone();
                move || ev.lock().unwrap().push("outer_commit_1")
            });
            tx_on_commit(|| panic!("simulated hook panic"));
            tx_on_commit({
                let ev = ev.clone();
                move || ev.lock().unwrap().push("outer_commit_2")
            });

            let ev_inner = ev.clone();
            let _: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
                tx_on_commit({
                    let ev = ev_inner.clone();
                    move || ev.lock().unwrap().push("inner_commit_should_not_fire")
                });
                tx_on_rollback({
                    let ev = ev_inner.clone();
                    move || ev.lock().unwrap().push("inner_rb_1")
                });
                tx_on_rollback({
                    let ev = ev_inner.clone();
                    move || ev.lock().unwrap().push("inner_rb_2")
                });
                Err(sqlx::Error::RowNotFound)
            })
            .await;

            Ok(())
        })
        .await;

        assert!(res.is_ok());
        assert_eq!(
            *events.lock().unwrap(),
            vec!["inner_rb_2", "inner_rb_1", "outer_commit_1", "outer_commit_2"]
        );
    }
}
