//! Transaksi ambient berbasis `tokio::task_local!`, hook `TxScope` (`on_commit` / `on_rollback`),
//! serta telemetri query dev-only (`#[cfg(debug_assertions)]`).

use crate::connection::DatabasePool;
use crate::transaction::Transaction;
use futures::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static SAVEPOINT_SEQ: AtomicU64 = AtomicU64::new(1);

/// Hook callback yang dijalankan saat transaksi commit (FIFO) atau rollback (LIFO).
pub type TxHook = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct TxScopeFrame {
    on_commit: Vec<TxHook>,
    on_rollback: Vec<TxHook>,
    #[cfg(any(test, feature = "testing"))]
    commit_labels: Vec<String>,
}

#[derive(Clone)]
struct ActiveTx {
    tx: Transaction,
    depth: usize,
    frames: Arc<Mutex<Vec<TxScopeFrame>>>,
    #[cfg(any(test, feature = "testing"))]
    test_commit_log: Option<Arc<Mutex<Vec<String>>>>,
}

tokio::task_local! {
    static AMBIENT_TX: ActiveTx;
    static CURRENT_REQUEST_ID: Arc<str>;
}

/// Kembalikan `request_id` aktif pada task saat ini jika di-scope oleh middleware HTTP.
pub fn current_request_id() -> Option<Arc<str>> {
    CURRENT_REQUEST_ID.try_with(Clone::clone).ok()
}

/// Jalankan future di dalam scope `request_id` untuk korelasi log ORM dan `TxScope`.
pub async fn scope_request_id<F: Future>(id: Arc<str>, fut: F) -> F::Output {
    CURRENT_REQUEST_ID.scope(id, fut).await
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
    tx_on_commit_named("anonymous", f);
}

/// Sama seperti [`tx_on_commit`], namun menyertakan label bernama yang dicatat pada
/// `TestTxGuard::commit_hook_names()` saat berada dalam mode rollback pengujian.
pub fn tx_on_commit_named(name: impl Into<String>, f: impl FnOnce() + Send + 'static) {
    let label = name.into();
    let mut opt = Some(Box::new(f) as TxHook);
    let _ = AMBIENT_TX.try_with(|active| {
        if let Ok(mut frames) = active.frames.lock() {
            if let Some(top) = frames.last_mut() {
                if let Some(hook) = opt.take() {
                    #[cfg(any(test, feature = "testing"))]
                    {
                        top.commit_labels.push(label.clone());
                        if active.test_commit_log.is_some() {
                            // Mode pengujian auto-rollback: tekan eksekusi side-effect.
                            drop(hook);
                            return;
                        }
                    }
                    #[cfg(not(any(test, feature = "testing")))]
                    let _ = &label;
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
        let sp_seq = SAVEPOINT_SEQ.fetch_add(1, Ordering::Relaxed);
        let sp_name = format!("pakem_sp_{sp_seq}");
        active.tx.savepoint(&sp_name).await.map_err(E::from)?;

        if let Ok(mut frames) = active.frames.lock() {
            frames.push(TxScopeFrame::default());
        }

        let scoped = AssertUnwindSafe(AMBIENT_TX.scope(
            ActiveTx {
                tx: active.tx.clone(),
                depth: next_depth,
                frames: active.frames.clone(),
                #[cfg(any(test, feature = "testing"))]
                test_commit_log: active.test_commit_log.clone(),
            },
            f(),
        ))
        .catch_unwind()
        .await;

        match scoped {
            Ok(Ok(val)) => {
                // Savepoint commit: buang on_rollback, promosikan on_commit & label ke parent frame.
                if let Ok(mut frames) = active.frames.lock() {
                    if let Some(mut child) = frames.pop() {
                        drop(child.on_rollback);
                        if let Some(parent) = frames.last_mut() {
                            parent.on_commit.append(&mut child.on_commit);
                            #[cfg(any(test, feature = "testing"))]
                            parent.commit_labels.append(&mut child.commit_labels);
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
                #[cfg(any(test, feature = "testing"))]
                test_commit_log: None,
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

// =========================================================================
// 🧪 TestTxGuard — Auto-Rollback DB Isolation (#[cfg(any(test, feature = "testing"))])
// =========================================================================

/// Guard transaksi pengujian yang otomatis melakukan `rollback` saat selesai/drop.
///
/// Seluruh pemanggilan `run_transactional_on` di dalam [`TestTxGuard::scope`] otomatis
/// menggunakan `SAVEPOINT` bersarang dan **menekan** eksekusi `tx_on_commit` (hanya mencatat
/// labelnya untuk assertion).
///
/// **Catatan SQLite**: untuk database `sqlite::memory:`, gunakan `max_connections = 1`.
#[cfg(any(test, feature = "testing"))]
pub struct TestTxGuard {
    tx: Option<Transaction>,
    frames: Arc<Mutex<Vec<TxScopeFrame>>>,
    commit_log: Arc<Mutex<Vec<String>>>,
    finished: bool,
}

#[cfg(any(test, feature = "testing"))]
impl TestTxGuard {
    /// Buka transaksi pengujian baru pada `pool`.
    pub async fn begin(pool: &DatabasePool) -> Result<Self, sqlx::Error> {
        let tx = pool.begin_transaction().await?;
        Ok(Self {
            tx: Some(tx),
            frames: Arc::new(Mutex::new(vec![TxScopeFrame::default()])),
            commit_log: Arc::new(Mutex::new(Vec::new())),
            finished: false,
        })
    }

    /// Akses transaksi aktif untuk query pengujian langsung.
    pub fn tx(&self) -> &Transaction {
        self.tx
            .as_ref()
            .expect("TestTxGuard sudah di-rollback")
    }

    /// Jalankan closure async di dalam ambient `TxScope` milik guard ini.
    pub async fn scope<T, F, Fut>(&self, f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let tx = self.tx().clone();
        AMBIENT_TX
            .scope(
                ActiveTx {
                    tx,
                    depth: 0,
                    frames: self.frames.clone(),
                    test_commit_log: Some(self.commit_log.clone()),
                },
                f(),
            )
            .await
    }

    /// Ambil daftar label `tx_on_commit` / `tx_on_commit_named` yang tercatat pada frame teratas.
    pub fn commit_hook_names(&self) -> Vec<String> {
        let mut names = self
            .commit_log
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if let Ok(frames) = self.frames.lock() {
            for frame in frames.iter() {
                names.extend(frame.commit_labels.iter().cloned());
            }
        }
        names
    }

    /// Jumlah hook `tx_on_commit` yang tercatat (belum/tidak dieksekusi).
    pub fn commit_hook_count(&self) -> usize {
        self.commit_hook_names().len()
    }

    /// Pastikan jumlah hook `tx_on_commit` yang tercatat sesuai ekspektasi.
    pub fn assert_commit_hook_count(&self, expected: usize) {
        let got = self.commit_hook_count();
        assert_eq!(
            got, expected,
            "Jumlah tx_on_commit tercatat ({got}) tidak sama dengan ekspektasi ({expected}): {:?}",
            self.commit_hook_names()
        );
    }

    /// Rollback deterministik seluruh perubahan pada transaksi pengujian.
    pub async fn rollback(mut self) -> Result<(), sqlx::Error> {
        self.finished = true;
        if let Ok(mut frames) = self.frames.lock() {
            frames.clear();
        }
        if let Some(tx) = self.tx.take() {
            tx.rollback().await?;
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "testing"))]
impl Drop for TestTxGuard {
    fn drop(&mut self) {
        if !self.finished {
            tracing::debug!(
                "TestTxGuard di-drop tanpa memanggil .rollback().await; SQLx akan me-rollback secara otomatis."
            );
        }
    }
}

/// Helper ergonomis untuk menjalankan satu pengujian terisolasi di dalam `TestTxGuard`
/// yang selalu di-rollback secara deterministik di akhir closure.
#[cfg(any(test, feature = "testing"))]
pub async fn run_tx_test<T, E, F, Fut>(pool: &DatabasePool, f: F) -> Result<T, E>
where
    E: From<sqlx::Error>,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let guard = TestTxGuard::begin(pool).await.map_err(E::from)?;
    let res = guard.scope(f).await;
    let _ = guard.rollback().await;
    res
}

#[cfg(all(test, any(feature = "sqlite", feature = "testing")))]
mod test_tx_tests {
    use super::*;
    use crate::connection::DatabasePool;
    use std::sync::atomic::AtomicUsize;

    async fn setup_sqlite_pool() -> DatabasePool {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        let tx = pool.begin_transaction().await.unwrap();
        tx.execute_raw("CREATE TABLE test_tx_items (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL)")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        pool
    }

    #[tokio::test]
    async fn test_tx_basic_isolation_and_rollback() {
        let pool = setup_sqlite_pool().await;
        let guard = TestTxGuard::begin(&pool).await.unwrap();
        guard
            .tx()
            .execute_raw("INSERT INTO test_tx_items (name) VALUES ('row_a')")
            .await
            .unwrap();
        let count_inside = guard
            .tx()
            .fetch_native_raw("SELECT COUNT(*) as cnt FROM test_tx_items", &[])
            .await
            .unwrap();
        assert_eq!(count_inside[0].get("cnt").unwrap().as_i64(), Some(1));
        guard.rollback().await.unwrap();

        let fresh = pool.begin_transaction().await.unwrap();
        let count_after = fresh
            .fetch_native_raw("SELECT COUNT(*) as cnt FROM test_tx_items", &[])
            .await
            .unwrap();
        assert_eq!(count_after[0].get("cnt").unwrap().as_i64(), Some(0));
        fresh.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn test_tx_nested_savepoint_commit_then_outer_rollback() {
        let pool = setup_sqlite_pool().await;
        let guard = TestTxGuard::begin(&pool).await.unwrap();
        let side_effect = Arc::new(AtomicUsize::new(0));
        let se = side_effect.clone();

        guard
            .scope(|| async {
                let res: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
                    let tx = current_tx().unwrap();
                    tx.execute_raw("INSERT INTO test_tx_items (name) VALUES ('nested_ok')")
                        .await?;
                    tx_on_commit_named("notify_created", move || {
                        se.fetch_add(1, Ordering::SeqCst);
                    });
                    Ok(())
                })
                .await;
                assert!(res.is_ok());
            })
            .await;

        let count_outer = guard
            .tx()
            .fetch_native_raw("SELECT COUNT(*) as cnt FROM test_tx_items", &[])
            .await
            .unwrap();
        assert_eq!(count_outer[0].get("cnt").unwrap().as_i64(), Some(1));
        guard.assert_commit_hook_count(1);
        assert_eq!(guard.commit_hook_names(), vec!["notify_created"]);
        assert_eq!(side_effect.load(Ordering::SeqCst), 0);

        guard.rollback().await.unwrap();

        let fresh = pool.begin_transaction().await.unwrap();
        let count_after = fresh
            .fetch_native_raw("SELECT COUNT(*) as cnt FROM test_tx_items", &[])
            .await
            .unwrap();
        assert_eq!(count_after[0].get("cnt").unwrap().as_i64(), Some(0));
        fresh.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn test_tx_nested_savepoint_rollback_preserves_outer_state_and_discards_hooks() {
        let pool = setup_sqlite_pool().await;
        let guard = TestTxGuard::begin(&pool).await.unwrap();
        let side_effect = Arc::new(AtomicUsize::new(0));
        let se = side_effect.clone();

        guard
            .tx()
            .execute_raw("INSERT INTO test_tx_items (name) VALUES ('row_a')")
            .await
            .unwrap();

        guard
            .scope(|| async {
                let res: Result<(), sqlx::Error> = run_transactional_on(&pool, || async {
                    let tx = current_tx().unwrap();
                    tx.execute_raw("INSERT INTO test_tx_items (name) VALUES ('row_b')")
                        .await?;
                    tx_on_commit_named("discarded_hook", move || {
                        se.fetch_add(1, Ordering::SeqCst);
                    });
                    Err(sqlx::Error::RowNotFound)
                })
                .await;
                assert!(res.is_err());
            })
            .await;

        let rows = guard
            .tx()
            .fetch_native_raw("SELECT name FROM test_tx_items ORDER BY id ASC", &[])
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("name").unwrap().as_str(), Some("row_a"));
        guard.assert_commit_hook_count(0);
        assert_eq!(side_effect.load(Ordering::SeqCst), 0);

        guard.rollback().await.unwrap();
    }
}

// =========================================================================
// 🐢 Production Slow-Query Redactor & Observability (Step 6B)
// =========================================================================

pub static TOTAL_QUERIES: AtomicU64 = AtomicU64::new(0);
pub static SLOW_QUERIES: AtomicU64 = AtomicU64::new(0);

/// Konfigurasi observabilitas slow-query (aktif di build release maupun debug).
#[derive(Debug, Clone, Copy)]
pub struct QueryObsConfig {
    pub slow_query_ms: u64,
    pub slow_query_error_ms: u64,
    pub fingerprint_max_len: usize,
}

impl Default for QueryObsConfig {
    fn default() -> Self {
        Self {
            slow_query_ms: 200,
            slow_query_error_ms: 2000,
            fingerprint_max_len: 240,
        }
    }
}

impl QueryObsConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(v) = std::env::var("PAKEM_SLOW_QUERY_MS") {
            if let Ok(n) = v.trim().parse::<u64>() {
                cfg.slow_query_ms = n;
            }
        }
        if let Ok(v) = std::env::var("PAKEM_SLOW_QUERY_ERROR_MS") {
            if let Ok(n) = v.trim().parse::<u64>() {
                cfg.slow_query_error_ms = n;
            }
        }
        if let Ok(v) = std::env::var("PAKEM_QUERY_FINGERPRINT_MAX_LEN") {
            if let Ok(n) = v.trim().parse::<usize>() {
                if n >= 16 {
                    cfg.fingerprint_max_len = n;
                }
            }
        }
        cfg
    }
}

/// Redaksi SQL untuk log produksi: ganti literal string `'...'` dan angka berdiri sendiri
/// menjadi `?`, rapikan spasi/baris baru, dan potong aman pada batas karakter UTF-8.
pub fn fingerprint_sql(sql: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(sql.len().min(max_len.saturating_add(4)));
    let bytes = sql.as_bytes();
    let mut i = 0usize;
    let mut prev_ws = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            if prev_ws && !out.is_empty() {
                out.push(' ');
            }
            out.push('?');
            prev_ws = false;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_whitespace() {
            prev_ws = true;
            i += 1;
            continue;
        }
        let prev_is_ident = out
            .as_bytes()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            && !prev_ws;
        if b.is_ascii_digit() && !prev_is_ident {
            if prev_ws && !out.is_empty() {
                out.push(' ');
            }
            out.push('?');
            prev_ws = false;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            continue;
        }

        let ch_str = &sql[i..];
        let Some(ch) = ch_str.chars().next() else {
            break;
        };
        if prev_ws && !out.is_empty() {
            out.push(' ');
        }
        out.push(ch);
        prev_ws = false;
        i += ch.len_utf8();
    }

    if out.len() > max_len {
        let mut end = max_len;
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push_str("...");
    }
    out
}

/// Catat slow query ter-redaksi bila `elapsed_ms >= cfg.slow_query_ms`.
/// Fast path: zero String allocation saat query cepat.
pub fn log_slow_query_if_needed(sql: &str, elapsed_ms: u64, cfg: &QueryObsConfig) {
    TOTAL_QUERIES.fetch_add(1, Ordering::Relaxed);
    if cfg.slow_query_ms == 0 || elapsed_ms < cfg.slow_query_ms {
        return;
    }
    SLOW_QUERIES.fetch_add(1, Ordering::Relaxed);
    let req_id = current_request_id();
    let fp = fingerprint_sql(sql, cfg.fingerprint_max_len);
    if cfg.slow_query_error_ms > 0 && elapsed_ms >= cfg.slow_query_error_ms {
        tracing::error!(
            target: "pakem_orm::slow_query",
            request_id = req_id.as_deref().unwrap_or("-"),
            duration_ms = elapsed_ms,
            sql = %fp,
            "slow query detected (error threshold)"
        );
    } else {
        tracing::warn!(
            target: "pakem_orm::slow_query",
            request_id = req_id.as_deref().unwrap_or("-"),
            duration_ms = elapsed_ms,
            sql = %fp,
            "slow query detected"
        );
    }
}

#[cfg(test)]
mod slow_query_tests {
    use super::*;

    #[test]
    fn fingerprint_sql_redacts_secrets_escapes_and_truncates_utf8() {
        let sql = "SELECT * FROM users\n  WHERE email = 'secret@example.com'\tAND pin = 123456";
        let fp = fingerprint_sql(sql, 240);
        assert_eq!(fp, "SELECT * FROM users WHERE email = ? AND pin = ?");
        assert!(!fp.contains("secret@example.com"));
        assert!(!fp.contains("123456"));

        let escaped = fingerprint_sql("SELECT * FROM users WHERE name = 'O''Brien'", 240);
        assert_eq!(escaped, "SELECT * FROM users WHERE name = ?");

        let unclosed = fingerprint_sql("SELECT 'éééé unclosed secret", 12);
        assert_eq!(unclosed, "SELECT ?");
        assert!(!unclosed.contains("secret"));

        let long_utf8 = fingerprint_sql("SELECT éééééééééééé", 12);
        assert!(long_utf8.ends_with("..."));
    }
}
