use std::marker::PhantomData;

/// Marker trait yang mengizinkan tipe nilai tertentu dipakai sebagai filter untuk kolom bertipe `ColTy`.
///
/// Memungkinkan `User::EMAIL.eq("a@b.id")` (`&str` untuk kolom `String` atau `Option<String>`),
/// sekaligus menolak tipe yang salah saat compile-time (mis. `User::ID.eq("x")` gagal dikompilasi).
pub trait ColumnValue<ColTy> {}

impl<T> ColumnValue<T> for T {}
impl ColumnValue<String> for &str {}
impl ColumnValue<Option<String>> for &str {}
impl<T> ColumnValue<Option<T>> for T {}

/// Representasi kolom model yang terikat pada tipe model `M` dan tipe kolom `T` saat compile-time.
pub struct Column<M, T> {
    name: &'static str,
    _marker: PhantomData<fn() -> (M, T)>,
}

impl<M, T> Clone for Column<M, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M, T> Copy for Column<M, T> {}

impl<M, T> Column<M, T> {
    /// Buat konstanta kolom baru (dipanggil oleh macro `#[derive(PakemModel)]`).
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            _marker: PhantomData,
        }
    }

    /// Nama kolom SQL.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Kondisi `column = value`.
    pub fn eq<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: "=",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column != value`.
    pub fn ne<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: "!=",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column > value`.
    pub fn gt<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: ">",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column >= value`.
    pub fn gte<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: ">=",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column < value`.
    pub fn lt<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: "<",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column <= value`.
    pub fn lte<V: ColumnValue<T>>(self, value: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: "<=",
            value: Some(value),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column LIKE pattern`.
    pub fn like<V: ColumnValue<T>>(self, pattern: V) -> Condition<M, V> {
        Condition {
            column: self.name,
            op: "LIKE",
            value: Some(pattern),
            _marker: PhantomData,
        }
    }

    /// Kondisi `column IS NULL`.
    pub fn is_null(self) -> Condition<M, i32> {
        Condition {
            column: self.name,
            op: "IS NULL",
            value: None,
            _marker: PhantomData,
        }
    }

    /// Kondisi `column IS NOT NULL`.
    pub fn is_not_null(self) -> Condition<M, i32> {
        Condition {
            column: self.name,
            op: "IS NOT NULL",
            value: None,
            _marker: PhantomData,
        }
    }

    /// Pengurutan `ORDER BY column ASC`.
    pub const fn asc(self) -> Order<M> {
        Order {
            column: self.name,
            dir: "ASC",
            _marker: PhantomData,
        }
    }

    /// Pengurutan `ORDER BY column DESC`.
    pub const fn desc(self) -> Order<M> {
        Order {
            column: self.name,
            dir: "DESC",
            _marker: PhantomData,
        }
    }
}

/// Kondisi filter bertipe untuk model `M` tanpa alokasi heap atau enum `Value`.
pub struct Condition<M, V> {
    pub(crate) column: &'static str,
    pub(crate) op: &'static str,
    pub(crate) value: Option<V>,
    _marker: PhantomData<fn() -> M>,
}

/// Klausa pengurutan bertipe untuk model `M`.
pub struct Order<M> {
    pub(crate) column: &'static str,
    pub(crate) dir: &'static str,
    _marker: PhantomData<fn() -> M>,
}

impl<M> Clone for Order<M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for Order<M> {}
