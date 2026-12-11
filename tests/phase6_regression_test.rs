mod common;

use common::{Post, Profile, Tag, User, sqlite_pool};
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "reserved_items", crate = "::pakem_orm")]
struct ReservedItem {
    pub id: i64,
    pub order: i64,
    pub group: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(naming = "snake_plural", crate = "::pakem_orm")]
struct Category {
    pub id: i64,
    pub name: String,
}

#[tokio::test]
async fn wp0_fixture_smoke_test() {
    let pool = sqlite_pool().await;

    let active_users = User::all(&pool).await.unwrap();
    assert_eq!(active_users.len(), 2); // id=1 soft-deleted

    let published_posts = Post::query(&pool)
        .where_eq("status", "published")
        .get()
        .await
        .unwrap();
    assert_eq!(published_posts.len(), 5); // id=7 soft-deleted

    let tags = Tag::all(&pool).await.unwrap();
    assert_eq!(tags.len(), 4);

    let prof = Profile::find_or_fail(&pool, 1).await.unwrap();
    assert_eq!(prof.kode_pegawai, "PEG001    ");
}

#[tokio::test]
async fn wp1_m2_soft_delete_missing_and_double_delete() {
    let pool = sqlite_pool().await;

    assert!(!Post::destroy(&pool, 9999).await.unwrap());
    assert!(Post::destroy(&pool, 1).await.unwrap());

    let t1 = Post::query(&pool)
        .with_trashed()
        .where_eq("id", 1i64)
        .first()
        .await
        .unwrap()
        .unwrap()
        .deleted_at;
    assert!(t1.is_some());

    // Kedua kali: tidak boleh menghapus lagi dan deleted_at tidak boleh berubah
    assert!(!Post::destroy(&pool, 1).await.unwrap());
    let t2 = Post::query(&pool)
        .with_trashed()
        .where_eq("id", 1i64)
        .first()
        .await
        .unwrap()
        .unwrap()
        .deleted_at;
    assert_eq!(t1, t2);
}

#[tokio::test]
async fn wp1_m3_parallel_inserts_unique_ids() {
    let pool = sqlite_pool().await;
    let mut handles = Vec::new();
    for i in 0..20 {
        let p = pool.clone();
        handles.push(tokio::spawn(async move {
            let tag = Tag {
                id: 0,
                name: format!("tag_{}", i),
            };
            tag.save(&p).await.unwrap()
        }));
    }
    let mut ids = Vec::new();
    for h in handles {
        ids.push(h.await.unwrap());
    }
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 20);
}

#[tokio::test]
async fn wp1_m4_update_model_without_updated_at() {
    let pool = sqlite_pool().await;
    let mut tag = Tag {
        id: 0,
        name: "awal".to_string(),
    };
    tag.id = tag.save(&pool).await.unwrap();
    tag.name = "diubah".to_string();
    tag.save(&pool).await.unwrap();

    let found = Tag::find_or_fail(&pool, tag.id).await.unwrap();
    assert_eq!(found.name, "diubah");
}

#[tokio::test]
async fn wp1_m5_reserved_keyword_columns_quoted() {
    let pool = sqlite_pool().await;
    sqlx::query(
        r#"CREATE TABLE reserved_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            "order" INTEGER NOT NULL,
            "group" TEXT NOT NULL
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    let mut item = ReservedItem {
        id: 0,
        order: 42,
        group: "vip".to_string(),
    };
    item.id = item.save(&pool).await.unwrap();
    item.order = 99;
    item.save(&pool).await.unwrap();

    let fetched = ReservedItem::find_or_fail(&pool, item.id).await.unwrap();
    assert_eq!(fetched.order, 99);
    assert_eq!(fetched.group, "vip");
}

#[test]
fn wp1_m6_pluralization_category_to_categories() {
    assert_eq!(Category::TABLE, "categories");
}

#[tokio::test]
async fn wp2_q1_empty_where_in_returns_none_and_deletes_none() {
    let pool = sqlite_pool().await;
    let kosong: Vec<i64> = vec![];

    assert!(
        User::query(&pool)
            .where_in("id", kosong.clone())
            .get()
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        User::query(&pool)
            .where_in("id", kosong)
            .delete()
            .await
            .unwrap(),
        0
    );
    assert_eq!(User::count(&pool).await.unwrap(), 2);
}

#[tokio::test]
async fn wp2_q2_or_where_with_soft_delete_must_not_leak_trashed() {
    let pool = sqlite_pool().await;
    // users: id=1 (A, active, soft-deleted), id=2 (B, active), id=3 (C, nonaktif)
    let rows = User::query(&pool)
        .where_eq("status", "nonaktif")
        .or_where_eq("name", "A")
        .get()
        .await
        .unwrap();
    assert!(rows.iter().all(|u| u.deleted_at.is_none()));
    assert_eq!(rows.len(), 1); // hanya C
}

#[tokio::test]
async fn wp2_q3_paginate_filtered_and_without_soft_delete() {
    let pool = sqlite_pool().await;
    let p = Post::query(&pool)
        .where_eq("status", "published")
        .paginate(1, 2)
        .await
        .unwrap();
    assert_eq!(p.total, 5);
    assert_eq!(p.last_page, 3);
    assert_eq!(p.items.len(), 2);

    // tabel tanpa deleted_at
    let t = Tag::query(&pool).paginate(1, 10).await.unwrap();
    assert_eq!(t.total, 4);
}

#[tokio::test]
async fn wp2_q4_increment_with_where_eq() {
    let pool = sqlite_pool().await;
    Post::query(&pool)
        .where_eq("id", 1i64)
        .increment("views", 5)
        .await
        .unwrap();
    assert_eq!(Post::find_or_fail(&pool, 1).await.unwrap().views, 15);
}

#[tokio::test]
async fn wp2_q5_sql_injection_rejected() {
    let pool = sqlite_pool().await;
    assert!(
        User::query(&pool)
            .order_by("name; DROP TABLE users", "ASC")
            .get()
            .await
            .is_err()
    );
    assert!(
        User::query(&pool)
            .order_by("name", "ASC, id")
            .get()
            .await
            .is_err()
    );
    assert!(
        User::query(&pool)
            .filter("name", "= 1 OR 1=1 --", "x")
            .get()
            .await
            .is_err()
    );
}

#[tokio::test]
async fn wp2_q6_multiple_order_by_and_having_before_where() {
    let pool = sqlite_pool().await;
    let sql = User::query(&pool)
        .order_by("name", "ASC")
        .order_by("id", "DESC")
        .to_sql();
    assert!(
        sql.contains("ORDER BY name ASC, id DESC")
            || sql.contains("ORDER BY \"name\" ASC, \"id\" DESC"),
        "sql was: {sql}"
    );

    // having dipanggil sebelum where: hasil harus tetap benar (user_id=2 punya 3 published)
    let rows = Post::query(&pool)
        .group_by("user_id")
        .having("COUNT(*)", ">", 2i64)
        .where_eq("status", "published")
        .get()
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].user_id, 2);
}

#[tokio::test]
async fn wp2_q8_where_has_on_table_without_deleted_at() {
    let pool = sqlite_pool().await;
    // Tambahkan user_id di tags? Atau pakai profiles (tanpa deleted_at!)
    let rows = User::query(&pool)
        .where_has("profiles", "user_id", "id")
        .get()
        .await;
    assert!(
        rows.is_ok(),
        "where_has on profiles failed: {:?}",
        rows.err()
    );
    assert_eq!(rows.unwrap().len(), 1);
}

#[test]
fn wp3_cond_tree_snapshots_per_dialect_and_nested_groups() {
    use chrono::NaiveDate;
    use pakem_orm::cond::{Cond, Ident, Joiner, Op, Value, compile_conditions};
    use pakem_orm::connection::DatabaseKind;
    use rust_decimal::Decimal;
    use uuid::Uuid;

    let status_col = Ident::parse("status", &[]).unwrap();
    let title_col = Ident::parse("title", &[]).unwrap();
    let id_col = Ident::parse("id", &[]).unwrap();
    let date_col = Ident::parse("created_on", &[]).unwrap();
    let price_col = Ident::parse("price", &[]).unwrap();
    let uid_col = Ident::parse("ext_id", &[]).unwrap();

    // 1. 3-level nested group + soft delete
    let conds = vec![(
        Joiner::And,
        Cond::Group(vec![
            (
                Joiner::And,
                Cond::Cmp(status_col.clone(), Op::Eq, Value::from("published")),
            ),
            (
                Joiner::Or,
                Cond::Group(vec![
                    (
                        Joiner::And,
                        Cond::Cmp(title_col.clone(), Op::Like, Value::from("%a%")),
                    ),
                    (
                        Joiner::And,
                        Cond::Group(vec![
                            (
                                Joiner::And,
                                Cond::In(id_col.clone(), vec![Value::Int(1), Value::Int(2)], false),
                            ),
                            (Joiner::Or, Cond::Null(id_col.clone(), true)),
                        ]),
                    ),
                ]),
            ),
        ]),
    )];
    let compiled = compile_conditions(&conds, Some(("posts", false)), DatabaseKind::Sqlite);
    assert_eq!(
        compiled.sql,
        "(status = ? OR (title LIKE ? AND (id IN (?, ?) OR id IS NOT NULL))) AND posts.deleted_at IS NULL"
    );
    assert_eq!(
        compiled.binds,
        vec![
            Value::Text("published".into()),
            Value::Text("%a%".into()),
            Value::Int(1),
            Value::Int(2),
        ]
    );

    // 2. Empty IN vs empty NOT IN
    let empty_in = compile_conditions(
        &[(Joiner::And, Cond::In(id_col.clone(), vec![], false))],
        None,
        DatabaseKind::Sqlite,
    );
    assert_eq!(empty_in.sql, "1 = 0");
    let empty_not_in = compile_conditions(
        &[(Joiner::And, Cond::In(id_col, vec![], true))],
        None,
        DatabaseKind::Sqlite,
    );
    assert_eq!(empty_not_in.sql, "1 = 1");

    // 3. Dialect placeholders for Date, Decimal, Uuid, Null
    let d = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    let dec = Decimal::new(1250, 2);
    let uid = Uuid::nil();
    let typed_conds = vec![
        (Joiner::And, Cond::Cmp(date_col, Op::Eq, Value::Date(d))),
        (
            Joiner::And,
            Cond::Cmp(price_col, Op::Gte, Value::Decimal(dec)),
        ),
        (Joiner::And, Cond::Cmp(uid_col, Op::Eq, Value::Uuid(uid))),
        (Joiner::And, Cond::Cmp(status_col, Op::Eq, Value::Null)),
    ];

    let pg = compile_conditions(&typed_conds, None, DatabaseKind::Postgres);
    assert_eq!(
        pg.sql,
        "created_on = ? AND price >= ? AND ext_id = ? AND status IS NULL"
    );
    assert_eq!(pg.binds.len(), 3);

    let mssql = compile_conditions(&typed_conds, None, DatabaseKind::Mssql);
    assert_eq!(
        mssql.sql,
        "created_on = CAST(? AS DATE) AND price >= CAST(? AS DECIMAL(38,10)) AND ext_id = CAST(? AS UNIQUEIDENTIFIER) AND status IS NULL"
    );
    assert_eq!(mssql.binds.len(), 3);
}

#[tokio::test]
async fn wp3_to_sql_with_bindings_orders_where_before_having() {
    let pool = sqlite_pool().await;
    let (sql, binds) = Post::query(&pool)
        .group_by("user_id")
        .having("COUNT(*)", ">", 2i64)
        .where_eq("status", "published")
        .to_sql_with_bindings();

    assert!(
        sql.ends_with("FROM posts WHERE status = ? AND deleted_at IS NULL GROUP BY user_id HAVING COUNT(*) > ?"),
        "sql was: {sql}"
    );
    assert_eq!(
        binds,
        vec![
            pakem_orm::cond::Value::Text("published".into()),
            pakem_orm::cond::Value::Int(2),
        ]
    );
}

#[tokio::test]
async fn wp4_join_left_right_cross_and_multi_table() {
    let pool = sqlite_pool().await;

    // 1. INNER JOIN: user 2 punya 3 active posts (+1 deleted), user 3 punya 3 posts -> 7 rows
    let inner_rows = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .get()
        .await
        .unwrap();
    assert_eq!(inner_rows.len(), 7);

    // 2. LEFT JOIN + where_null on right table: users aktif tanpa profile -> user 3
    let no_profile = User::query(&pool)
        .left_join("profiles", "profiles.user_id", "users.id")
        .where_null("profiles.id")
        .get()
        .await
        .unwrap();
    assert_eq!(no_profile.len(), 1);
    assert_eq!(no_profile[0].id, 3);

    // 3. RIGHT JOIN SQL snapshot + execution
    let right_q = Profile::query(&pool).right_join("users", "users.id", "profiles.user_id");
    assert!(
        right_q.to_sql().contains("profiles.\"id\"")
            && right_q
                .to_sql()
                .contains("FROM profiles RIGHT JOIN users ON users.id = profiles.user_id"),
        "sql was: {}",
        right_q.to_sql()
    );

    // 4. CROSS JOIN (tanpa ON)
    let cross_q = User::query(&pool).cross_join("tags");
    assert!(
        cross_q.to_sql().contains("CROSS JOIN tags") && !cross_q.to_sql().contains(" ON "),
        "sql was: {}",
        cross_q.to_sql()
    );
    let cross_rows = cross_q.get().await.unwrap();
    // 2 active users * 4 tags = 8
    assert_eq!(cross_rows.len(), 8);

    // 5. Multi-level 3-table join: users -> posts -> comments
    let three_tbl = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .join("comments", "comments.post_id", "posts.id")
        .where_null("comments.deleted_at")
        .get()
        .await
        .unwrap();
    assert_eq!(three_tbl.len(), 2);
    assert!(three_tbl.iter().all(|u| u.id == 2));
}

#[tokio::test]
async fn wp4_on_or_on_on_value_join_op_and_bind_order() {
    let pool = sqlite_pool().await;

    // Verifikasi urutan bind: join_binds -> where_binds -> having_binds
    let (sql, binds) = User::query(&pool)
        .from_as("u")
        .join("posts AS p", "p.user_id", "u.id")
        .on_value("p.status", "=", "published")
        .on("p.views", ">=", "u.views")
        .or_on("p.id", "=", "u.id")
        .join_not_deleted()
        .where_eq("status", "active")
        .group_by("id")
        .having("COUNT(*)", ">", 0i64)
        .to_sql_with_bindings();

    assert!(
        sql.contains("SELECT u.\"id\"")
            && sql.contains("FROM users AS u INNER JOIN posts AS p ON p.user_id = u.id AND p.status = ? AND p.views >= u.views OR p.id = u.id AND p.deleted_at IS NULL WHERE u.status = ? AND u.deleted_at IS NULL GROUP BY u.id HAVING COUNT(*) > ?"),
        "sql was: {sql}"
    );
    assert_eq!(
        binds,
        vec![
            pakem_orm::cond::Value::Text("published".into()),
            pakem_orm::cond::Value::Text("active".into()),
            pakem_orm::cond::Value::Int(0),
        ]
    );

    // Eksekusi join_op (<, !=)
    let op_rows = User::query(&pool)
        .join_op("posts", "posts.views", ">", "users.views")
        .get()
        .await
        .unwrap();
    assert!(!op_rows.is_empty());
}

#[tokio::test]
async fn wp4_auto_qualify_and_soft_delete_ambiguity() {
    let pool = sqlite_pool().await;

    // status, id, dan deleted_at ada di users DAN posts; tanpa prefix manual harus tetap berhasil!
    let rows = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .join_not_deleted()
        .where_eq("status", "active")
        .order_by("id", "DESC")
        .get()
        .await
        .unwrap();

    // User 2 (active) punya 3 non-deleted posts (id 1,2,3) -> 3 rows, User 1 soft-deleted tersaring
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|u| u.id == 2));
}

#[tokio::test]
async fn wp4_paginate_distinct_and_count_distinct() {
    let pool = sqlite_pool().await;

    // User 2 punya 3 published posts, User 3 punya 2 published posts -> 5 joined rows, tapi hanya 2 unique users!
    let distinct_cnt = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .on_value("posts.status", "=", "published")
        .join_not_deleted()
        .count_distinct("id")
        .await
        .unwrap();
    assert_eq!(distinct_cnt, 2);

    let page = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .on_value("posts.status", "=", "published")
        .join_not_deleted()
        .paginate(1, 10)
        .await
        .unwrap();
    assert_eq!(
        page.total, 2,
        "paginate total harus distinct user.id, bukan 5"
    );
}

#[tokio::test]
async fn wp4_table_query_builder_join_alias_and_duplicate_col_error() {
    let pool = sqlite_pool().await;
    let tx = pool.begin().await.unwrap();

    // 1. Alias table("users AS u") + join + on_value + where_eq
    let rows = tx
        .table("users AS u")
        .select("u.id AS user_id, u.name, p.id AS post_id, p.title")
        .join("posts AS p", "p.user_id", "u.id")
        .on_value("p.status", "=", "published")
        .join_not_deleted()
        .where_eq("status", "active")
        .get()
        .await
        .unwrap();
    // user 1 (deleted) punya 0 post, user 2 punya 3 active published posts (+1 deleted tersaring), user 3 nonaktif
    assert_eq!(rows.len(), 3);

    // 2. Duplicate column name (`id` dari users dan `id` dari posts) harus mengembalikan error jelas
    let dup_err = tx
        .table("users")
        .select("users.id, posts.id")
        .join("posts", "posts.user_id", "users.id")
        .get()
        .await
        .unwrap_err();
    let msg = dup_err.to_string();
    assert!(
        msg.contains("id") && msg.contains("AS"),
        "duplicate col error was: {msg}"
    );

    // 3. update/delete dengan join di TableQueryBuilder harus ditolak
    let upd_err = tx
        .table("users")
        .join("posts", "posts.user_id", "users.id")
        .update([("name", "X")])
        .await
        .unwrap_err();
    assert!(upd_err.to_string().contains("where_in"));

    let del_err = tx
        .table("users")
        .join("posts", "posts.user_id", "users.id")
        .delete()
        .await
        .unwrap_err();
    assert!(del_err.to_string().contains("where_in"));

    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn wp4_validation_and_mutation_guards() {
    let pool = sqlite_pool().await;

    // 1. update/delete dengan JOIN di QueryBuilder harus error
    let upd_err = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .update([("name", "X")])
        .await
        .unwrap_err();
    assert!(upd_err.to_string().contains("where_in"));

    let del_err = User::query(&pool)
        .join("posts", "posts.user_id", "users.id")
        .delete()
        .await
        .unwrap_err();
    assert!(del_err.to_string().contains("where_in"));

    // 2. Illegal table/operator characters -> error on get()
    let bad_tbl = User::query(&pool)
        .join("posts; DROP TABLE users", "posts.user_id", "users.id")
        .get()
        .await;
    assert!(bad_tbl.is_err());

    let bad_op = User::query(&pool)
        .join_op("posts", "posts.user_id", "UNION", "users.id")
        .get()
        .await;
    assert!(bad_op.is_err());

    // 3. on()/on_value()/join_not_deleted() sebelum join() -> tidak panic, error saat eksekusi
    let no_join_on = User::query(&pool).on("a.id", "=", "b.id").get().await;
    assert!(no_join_on.is_err());

    let no_join_val = User::query(&pool).on_value("a.id", "=", 1i64).first().await;
    assert!(no_join_val.is_err());

    let no_join_nd = User::query(&pool).join_not_deleted().count().await;
    assert!(no_join_nd.is_err());
}

#[test]
fn wp5_row_getters_strict_and_loose_and_deref() {
    use pakem_orm::Row;
    use rust_decimal::Decimal;
    use serde_json::json;
    use std::str::FromStr;

    let row = Row(json!({
        "name": "Budi",
        "kode_pegawai": "A001     ",
        "age": 25,
        "age_str": " 42 ",
        "bad_int": "abc",
        "score": "98.5",
        "flag_bool": true,
        "flag_num": 1,
        "flag_str_one": "1",
        "flag_str_t": "t",
        "amount": "1234.50",
        "nullable": null
    }));

    // 1. string & text
    assert_eq!(row.string("name").unwrap(), "Budi");
    assert_eq!(row.text("kode_pegawai").unwrap(), "A001");

    // 2. missing, NULL, and wrong type on string() -> error menyebut kolom tersedia
    let missing_err = row.string("tidak_ada").unwrap_err().to_string();
    assert!(
        missing_err.contains("tidak_ada") && missing_err.contains("name"),
        "err: {missing_err}"
    );
    assert!(row.string("nullable").is_err());
    assert!(row.string("age").is_err());

    // 3. int & float
    assert_eq!(row.int("age").unwrap(), 25);
    assert_eq!(row.int("age_str").unwrap(), 42);
    let bad_int_err = row.int("bad_int").unwrap_err().to_string();
    assert!(
        bad_int_err.contains("bad_int") && bad_int_err.contains("abc"),
        "err: {bad_int_err}"
    );
    assert!((row.float("score").unwrap() - 98.5).abs() < 1e-6);
    assert!(row.float("bad_int").is_err());

    // 4. boolean & decimal
    assert!(row.boolean("flag_bool").unwrap());
    assert!(row.boolean("flag_num").unwrap());
    assert!(row.boolean("flag_str_one").unwrap());
    assert!(row.boolean("flag_str_t").unwrap());
    assert_eq!(
        row.decimal("amount").unwrap(),
        Decimal::from_str("1234.50").unwrap()
    );

    // 5. opt_* & *_or tidak pernah error
    assert_eq!(row.opt_str("nullable"), None);
    assert_eq!(row.opt_str("tidak_ada"), None);
    assert_eq!(row.opt_int("nullable"), None);
    assert_eq!(row.opt_int("age_str"), Some(42));
    assert_eq!(row.str_or("nullable", "anon"), "anon");
    assert_eq!(row.int_or("nullable", 99), 99);

    // 6. Kompatibilitas mundur: Deref ke serde_json::Value & Serialize transparan
    assert_eq!(row.get("name").and_then(|v| v.as_str()), Some("Budi"));
    let serialized = serde_json::to_value(&row).unwrap();
    assert_eq!(serialized["name"], "Budi");
}

#[derive(Debug, Deserialize)]
struct UserPegawaiDto {
    id: i64,
    name: String,
    #[serde(deserialize_with = "pakem_orm::serde::trim")]
    kode_pegawai: String,
}

#[derive(Debug, Deserialize)]
struct SerdeHelpersDto {
    #[serde(deserialize_with = "pakem_orm::serde::trim_opt")]
    opt_trimmed: Option<String>,
    #[serde(deserialize_with = "pakem_orm::serde::empty_as_none")]
    opt_empty: Option<String>,
    #[serde(deserialize_with = "pakem_orm::serde::bool_from_any")]
    active: bool,
    #[serde(deserialize_with = "pakem_orm::serde::string_from_number")]
    code: String,
    #[serde(deserialize_with = "pakem_orm::serde::decimal_from_any")]
    price: rust_decimal::Decimal,
}

#[tokio::test]
async fn wp5_table_builder_row_first_as_value_pluck_and_join_alias() {
    let pool = sqlite_pool().await;
    let tx = pool.begin().await.unwrap();

    // 1. first_or_fail (ok & RowNotFound)
    let row = tx
        .table("users")
        .where_eq("id", 2)
        .first_or_fail()
        .await
        .unwrap();
    assert_eq!(row.string("name").unwrap(), "B");
    assert_eq!(row.get("name").and_then(|v| v.as_str()), Some("B"));

    let not_found = tx.table("users").where_eq("id", 9999).first_or_fail().await;
    assert!(matches!(not_found, Err(sqlx::Error::RowNotFound)));

    // 2. first_as & get_as dengan #[serde(deserialize_with = "pakem_orm::serde::trim")]
    let pegawai: UserPegawaiDto = tx
        .table("users AS u")
        .select("u.id, u.name, pr.kode_pegawai")
        .join("profiles AS pr", "pr.user_id", "u.id")
        .where_eq("u.id", 2)
        .first_as()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pegawai.id, 2);
    assert_eq!(pegawai.name, "B");
    assert_eq!(pegawai.kode_pegawai, "PEG001");

    let all_pegawai: Vec<UserPegawaiDto> = tx
        .table("users AS u")
        .select("u.id, u.name, pr.kode_pegawai")
        .join("profiles AS pr", "pr.user_id", "u.id")
        .get_as()
        .await
        .unwrap();
    assert_eq!(all_pegawai.len(), 1);

    // 3. value_string, value_int, value_float, pluck_string, pluck_int, exists
    let val_name = tx
        .table("users")
        .where_eq("id", 2)
        .value_string("name")
        .await
        .unwrap();
    assert_eq!(val_name.as_deref(), Some("B"));

    let val_views = tx
        .table("users")
        .where_eq("id", 2)
        .value_int("views")
        .await
        .unwrap();
    assert_eq!(val_views, Some(20));

    let val_missing = tx
        .table("users")
        .where_eq("id", 9999)
        .value_string("name")
        .await
        .unwrap();
    assert_eq!(val_missing, None);

    let names = tx
        .table("users")
        .order_by("id", "ASC")
        .pluck_string("name")
        .await
        .unwrap();
    assert_eq!(names, vec!["A", "B", "C"]);

    let ids = tx
        .table("users")
        .order_by("id", "ASC")
        .pluck_int("id")
        .await
        .unwrap();
    assert_eq!(ids, vec![1, 2, 3]);

    assert!(tx.table("users").where_eq("id", 2).exists().await.unwrap());
    assert!(
        !tx.table("users")
            .where_eq("id", 9999)
            .exists()
            .await
            .unwrap()
    );

    // 4. Join dengan alias kolom (`posts.title AS post_title`) via Row::string
    let joined = tx
        .table("users")
        .select("users.id, users.name, posts.title AS post_title")
        .join("posts", "posts.user_id", "users.id")
        .where_eq("users.id", 2)
        .order_by("posts.id", "ASC")
        .first_or_fail()
        .await
        .unwrap();
    assert_eq!(joined.string("post_title").unwrap(), "Post 1");

    // 5. Semua helper serde
    let dto: SerdeHelpersDto = serde_json::from_value(serde_json::json!({
        "opt_trimmed": "   ",
        "opt_empty": "",
        "active": "t",
        "code": 10293,
        "price": "45000.75"
    }))
    .unwrap();
    assert_eq!(dto.opt_trimmed, None);
    assert_eq!(dto.opt_empty, None);
    assert!(dto.active);
    assert_eq!(dto.code, "10293");
    assert_eq!(dto.price.to_string(), "45000.75");

    tx.rollback().await.unwrap();
}

#[test]
fn wp6_dialect_snapshots_for_year_month_like_and_subqueries() {
    use pakem_orm::cond::{Cond, Ident, Joiner, Op, SubQuery, Value, compile_conditions};
    use pakem_orm::connection::DatabaseKind;

    let col = Ident::parse("created_at", &[]).unwrap();
    let title = Ident::parse("title", &[]).unwrap();
    let id = Ident::parse("id", &[]).unwrap();

    let conds = vec![
        (Joiner::And, Cond::YearEq(col.clone(), 2026)),
        (Joiner::And, Cond::MonthEq(col, 12)),
        (
            Joiner::And,
            Cond::LikeEscaped(title, false, "%100\\%%".to_string()),
        ),
        (
            Joiner::And,
            Cond::InSubquery(
                id,
                Box::new(SubQuery {
                    sql: "SELECT user_id FROM posts WHERE status = ?".to_string(),
                    binds: vec![Value::Text("published".into())],
                }),
                false,
            ),
        ),
        (
            Joiner::And,
            Cond::SubqueryCmp(
                Box::new(SubQuery {
                    sql: "SELECT COUNT(*) FROM posts WHERE posts.user_id = users.id".to_string(),
                    binds: vec![],
                }),
                Op::Gte,
                Value::Int(2),
            ),
        ),
    ];

    let sqlite = compile_conditions(&conds, None, DatabaseKind::Sqlite);
    assert_eq!(
        sqlite.sql,
        "CAST(strftime('%Y', created_at) AS INTEGER) = ? AND CAST(strftime('%m', created_at) AS INTEGER) = ? AND title LIKE ? ESCAPE '\\' AND id IN (SELECT user_id FROM posts WHERE status = ?) AND (SELECT COUNT(*) FROM posts WHERE posts.user_id = users.id) >= ?"
    );
    assert_eq!(sqlite.binds.len(), 5);

    let pg = compile_conditions(&conds, None, DatabaseKind::Postgres);
    assert_eq!(
        pg.sql,
        "EXTRACT(YEAR FROM created_at) = ? AND EXTRACT(MONTH FROM created_at) = ? AND title LIKE ? ESCAPE '\\' AND id IN (SELECT user_id FROM posts WHERE status = ?) AND (SELECT COUNT(*) FROM posts WHERE posts.user_id = users.id) >= ?"
    );

    let mysql = compile_conditions(&conds, None, DatabaseKind::MySql);
    assert_eq!(
        mysql.sql,
        "YEAR(created_at) = ? AND MONTH(created_at) = ? AND title LIKE ? ESCAPE '\\' AND id IN (SELECT user_id FROM posts WHERE status = ?) AND (SELECT COUNT(*) FROM posts WHERE posts.user_id = users.id) >= ?"
    );

    let mssql = compile_conditions(&conds, None, DatabaseKind::Mssql);
    assert_eq!(mysql.sql, mssql.sql);
}

#[tokio::test]
async fn wp6_comparisons_text_escape_search_and_sort_whitelist() {
    let pool = sqlite_pool().await;

    // Seed posts with literal '%' and '_' to verify escape_like
    Post::create(
        &pool,
        Post {
            user_id: 2,
            title: "Diskon 100% Mantap".to_string(),
            status: "published".to_string(),
            views: 75,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    Post::create(
        &pool,
        Post {
            user_id: 2,
            title: "Diskon 1000 Mantap".to_string(),
            status: "published".to_string(),
            views: 80,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // contains("title", "100%") hanya boleh cocok "Diskon 100% Mantap", bukan "1000"!
    let matched = Post::query(&pool)
        .contains("title", "100%")
        .get()
        .await
        .unwrap();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].title, "Diskon 100% Mantap");

    let starts = Post::query(&pool)
        .starts_with("title", "Diskon 100%")
        .get()
        .await
        .unwrap();
    assert_eq!(starts.len(), 1);

    let ends = Post::query(&pool)
        .ends_with("title", "100% Mantap")
        .get()
        .await
        .unwrap();
    assert_eq!(ends.len(), 1);

    // where_gt, where_gte, where_lt, where_lte, where_not, where_column
    let gt_rows = Post::query(&pool)
        .where_gt("views", 30i64)
        .where_lte("views", 80i64)
        .where_not("status", "draft")
        .order_by_desc("views")
        .get()
        .await
        .unwrap();
    assert_eq!(gt_rows.len(), 4); // views 80, 75, 50, 40

    let col_cmp = Post::query(&pool)
        .where_column("views", ">", "user_id")
        .count()
        .await
        .unwrap();
    assert!(col_cmp >= 6);

    // search across multiple columns
    let searched = Post::query(&pool)
        .search(&["title", "status"], "Draft")
        .get()
        .await
        .unwrap();
    assert_eq!(searched.len(), 1);

    // sort_by whitelist validation
    let valid_sort = Post::query(&pool)
        .sort_by("views", "DESC", &["id", "views"])
        .get()
        .await;
    assert!(valid_sort.is_ok());

    let bad_sort = Post::query(&pool)
        .sort_by("email; DROP TABLE posts", "DESC", &["id", "views"])
        .get()
        .await;
    assert!(bad_sort.is_err());

    // in_random_order
    let rand_sql = Post::query(&pool).in_random_order().to_sql();
    assert!(
        rand_sql.contains("ORDER BY RANDOM()"),
        "sql was: {rand_sql}"
    );
}

fn scope_active_users(q: QueryBuilder<'_, User>) -> QueryBuilder<'_, User> {
    q.where_eq("status", "active")
}

#[tokio::test]
async fn wp6_chrono_subqueries_relations_scope_and_when_some() {
    use chrono::NaiveDate;

    let pool = sqlite_pool().await;

    // 1. Chrono NaiveDate + where_year + where_month + where_between
    let today = chrono::Utc::now().date_naive();
    let by_date = Post::query(&pool)
        .where_date("created_at", today)
        .count()
        .await
        .unwrap();
    assert!(by_date >= 5);

    let year_cnt = Post::query(&pool)
        .where_year(
            "created_at",
            today.format("%Y").to_string().parse::<i32>().unwrap(),
        )
        .where_month(
            "created_at",
            today.format("%m").to_string().parse::<u32>().unwrap(),
        )
        .count()
        .await
        .unwrap();
    assert!(year_cnt >= 5);

    let d1 = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2030, 12, 31).unwrap();
    let between_sql = Post::query(&pool)
        .where_between("created_at", d1, d2)
        .to_sql();
    assert!(between_sql.contains("created_at BETWEEN ? AND ?"));

    // 2. Subquery: where_exists, where_not_exists, where_in_query
    let sub_posts = Post::query(&pool)
        .select("user_id")
        .where_eq("status", "draft");
    let users_with_draft = User::query(&pool)
        .where_in_query("id", sub_posts)
        .get()
        .await
        .unwrap();
    assert_eq!(users_with_draft.len(), 1);
    assert_eq!(users_with_draft[0].id, 3);

    let sub_exists = Post::query(&pool)
        .select("1")
        .where_column("posts.user_id", "=", "users.id")
        .where_eq("status", "draft");
    let users_exists = User::query(&pool)
        .where_exists(sub_exists)
        .get()
        .await
        .unwrap();
    assert_eq!(users_exists.len(), 1);
    assert_eq!(users_exists[0].id, 3);

    // 3. Relasi: where_has_where & has_count
    let has_published = User::query(&pool)
        .where_has_where("posts", "user_id", "id", |q| {
            q.where_eq("status", "published")
        })
        .get()
        .await
        .unwrap();
    assert_eq!(has_published.len(), 2); // user 2 & 3

    let heavy_posters = User::query(&pool)
        .has_count("posts", "user_id", "id", ">=", 4)
        .get()
        .await
        .unwrap();
    assert_eq!(heavy_posters.len(), 1);
    assert_eq!(heavy_posters[0].id, 2); // user 2 has 4 posts (1,2,3,7)

    // 4. when_some & scope
    let opt_status: Option<&str> = Some("active");
    let opt_none: Option<&str> = None;
    let scoped = User::query(&pool)
        .scope(scope_active_users)
        .when_some(opt_status, |q, s| q.where_eq("status", s))
        .when_some(opt_none, |q, s| q.where_eq("name", s))
        .get()
        .await
        .unwrap();
    assert_eq!(scoped.len(), 1);
    assert_eq!(scoped[0].id, 2);
}

#[tokio::test]
async fn wp6_results_sole_cursor_paginate_chunk_by_id_and_table_helpers() {
    let pool = sqlite_pool().await;

    // 1. sole(): 1 row -> Ok, 0 rows -> RowNotFound, >1 rows -> Protocol error
    let one = User::query(&pool).where_eq("id", 2).sole().await.unwrap();
    assert_eq!(one.name, "B");
    assert!(matches!(
        User::query(&pool).where_eq("id", 999).sole().await,
        Err(sqlx::Error::RowNotFound)
    ));
    assert!(User::query(&pool).sole().await.is_err());

    // 2. value_string, value_int, value_float, pluck_int, sum_i64, sum_decimal
    let v_str = User::query(&pool)
        .where_eq("id", 2)
        .value_string("name")
        .await
        .unwrap();
    assert_eq!(v_str.as_deref(), Some("B"));
    let v_int = User::query(&pool)
        .where_eq("id", 2)
        .value_int("views")
        .await
        .unwrap();
    assert_eq!(v_int, Some(20));
    let v_flt = User::query(&pool)
        .where_eq("id", 2)
        .value_float("views")
        .await
        .unwrap();
    assert_eq!(v_flt, Some(20.0));
    let p_int = User::query(&pool)
        .order_by("id", "ASC")
        .pluck_int("id")
        .await
        .unwrap();
    assert_eq!(p_int, vec![2, 3]);
    let s_i64 = User::query(&pool).sum_i64("views").await.unwrap();
    assert_eq!(s_i64, 25);
    let s_dec = User::query(&pool).sum_decimal("views").await.unwrap();
    assert_eq!(s_dec.to_string(), "25");

    // 3. cursor_paginate
    let page1 = Post::query(&pool)
        .cursor_paginate("id", None, 2)
        .await
        .unwrap();
    assert_eq!(page1.items.len(), 2);
    assert!(page1.has_more);
    assert_eq!(page1.next_cursor, Some(2));
    let page2 = Post::query(&pool)
        .cursor_paginate("id", page1.next_cursor, 2)
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 2);
    assert_eq!(page2.items[0].id, 3);

    // 4. chunk_by_id
    let mut chunk_ids = Vec::new();
    Post::query(&pool)
        .chunk_by_id(2, "id", |items| {
            for item in items {
                chunk_ids.push(item.id);
            }
            async { Ok(()) }
        })
        .await
        .unwrap();
    assert_eq!(chunk_ids, vec![1, 2, 3, 4, 5, 6]);

    // 5. TableQueryBuilder WP6 helpers
    let tx = pool.begin().await.unwrap();
    let rows = tx
        .table("posts")
        .where_gt("views", 15i64)
        .where_group(|q| q.contains("title", "Post").where_eq("status", "published"))
        .order_by_desc("views")
        .get()
        .await
        .unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].int("views").unwrap(), 50);
    tx.rollback().await.unwrap();
}
