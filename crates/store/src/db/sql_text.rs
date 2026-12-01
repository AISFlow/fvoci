//! The SQL text a statement is built from: static pieces ([`IntoSql`]) and the
//! fragments made of them ([`SqlFragment`]).

use super::SqlFragment;

impl SqlFragment {
    pub(crate) fn new() -> Self {
        Self(String::new())
    }

    pub(crate) fn of(parts: &[&'static str]) -> Self {
        Self(parts.concat())
    }

    pub(crate) fn push(&mut self, part: &'static str) -> &mut Self {
        self.0.push_str(part);
        self
    }

    pub(crate) fn push_fragment(&mut self, part: &Self) -> &mut Self {
        self.0.push_str(&part.0);
        self
    }
}

mod sealed {
    pub(crate) trait Sealed {}
}

/// Sealed trait implemented only for `'static` SQL string slices/arrays and
/// [`SqlFragment`], rejecting dynamic `String` / `&str` formatting at compile time.
pub(crate) trait IntoSql: sealed::Sealed {
    fn into_sql_string(self) -> String;
    fn push_sql_into(self, out: &mut String);
}

impl sealed::Sealed for &'static str {}
impl IntoSql for &'static str {
    fn into_sql_string(self) -> String {
        self.to_owned()
    }

    fn push_sql_into(self, out: &mut String) {
        out.push_str(self);
    }
}

impl<const N: usize> sealed::Sealed for [&'static str; N] {}
impl<const N: usize> IntoSql for [&'static str; N] {
    fn into_sql_string(self) -> String {
        self.concat()
    }

    fn push_sql_into(self, out: &mut String) {
        for part in self {
            out.push_str(part);
        }
    }
}

impl<const N: usize> sealed::Sealed for &[&'static str; N] {}
impl<const N: usize> IntoSql for &[&'static str; N] {
    fn into_sql_string(self) -> String {
        self.concat()
    }

    fn push_sql_into(self, out: &mut String) {
        for part in self {
            out.push_str(part);
        }
    }
}

impl sealed::Sealed for &[&'static str] {}
impl IntoSql for &[&'static str] {
    fn into_sql_string(self) -> String {
        self.concat()
    }

    fn push_sql_into(self, out: &mut String) {
        for part in self {
            out.push_str(part);
        }
    }
}

impl sealed::Sealed for &SqlFragment {}
impl IntoSql for &SqlFragment {
    fn into_sql_string(self) -> String {
        self.0.clone()
    }

    fn push_sql_into(self, out: &mut String) {
        out.push_str(&self.0);
    }
}
