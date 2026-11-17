//! `flora-client-request` — request-building contracts of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. DTO ownership: `next-architecture.md` §5; crate rules:
//! `architecture.md` §2.3. This is the contracts layer — no I/O and no dependency on other
//! workspace crates. Transport adapters (`flora-client-web`, `flora-client-http`,
//! `flora-client-ffi`) execute what is described here; they do not build requests themselves.
//!
//! Deliberately absent in this scaffold (`documents/plan/w0b-scaffold-plan.md` §3, item P1-2):
//!
//! - `ClientRequest` (method/path/headers/body/errors) and the request builder — P3-1.

/// HTTP method of a client request.
///
/// The vocabulary is closed: it covers the methods the client transport issues, and the shell
/// 401-replay rule (`GET`/`HEAD`/`OPTIONS`) is expressible through [`Self::is_safe`].
///
/// External consumers must include a wildcard arm in `match` because the enum is non-exhaustive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClientRequestMethod {
    /// `GET` — retrieve a representation.
    Get,
    /// `HEAD` — retrieve metadata without a body.
    Head,
    /// `POST` — submit a payload.
    Post,
    /// `PUT` — replace a representation.
    Put,
    /// `PATCH` — partially modify a representation.
    Patch,
    /// `DELETE` — remove a representation.
    Delete,
    /// `OPTIONS` — discover communication options.
    Options,
}

impl ClientRequestMethod {
    /// Method token as it is written on the wire, uppercase per RFC 9110.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
        }
    }

    /// Whether the method is safe, i.e. read-only and replayable without side effects.
    #[must_use]
    pub const fn is_safe(self) -> bool {
        matches!(self, Self::Get | Self::Head | Self::Options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant, with the method token it must produce and its safety.
    const ALL: [(ClientRequestMethod, &str, bool); 7] = [
        (ClientRequestMethod::Get, "GET", true),
        (ClientRequestMethod::Head, "HEAD", true),
        (ClientRequestMethod::Post, "POST", false),
        (ClientRequestMethod::Put, "PUT", false),
        (ClientRequestMethod::Patch, "PATCH", false),
        (ClientRequestMethod::Delete, "DELETE", false),
        (ClientRequestMethod::Options, "OPTIONS", true),
    ];

    #[test]
    fn as_str_is_the_uppercase_http_method() {
        for (method, expected, _) in ALL {
            assert_eq!(method.as_str(), expected, "{method:?}");
        }
    }

    #[test]
    fn only_get_head_and_options_are_safe() {
        for (method, token, expected) in ALL {
            assert_eq!(method.is_safe(), expected, "{token}");
        }
    }
}
