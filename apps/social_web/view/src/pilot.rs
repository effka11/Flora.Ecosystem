#![forbid(unsafe_code)]
//! Deterministic read-only data for the G1 SSR pilot.
//!
//! P5-1 measures SSR/a11y/SEO/dev velocity on fixed content. Production data
//! loading (`/_internal/upstream/*` / `flora-api`) is P4-1b/P6-1; this module is
//! not a second data path. The authenticated `/notifications` shell reads the
//! fixture only as a recorded non-production P6-1 slice until its closed wire
//! contract lands (see `documents/plan/p6_1_evidence.md`).

/// One pilot post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Post {
    /// Owner username.
    pub author: &'static str,
    /// Display name.
    pub author_name: &'static str,
    /// Post title.
    pub title: &'static str,
    /// Short excerpt.
    pub excerpt: &'static str,
}

/// One pilot profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// URL username.
    pub username: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Profile bio.
    pub bio: &'static str,
}

/// Fixed pilot posts (fictional content).
pub const POSTS: &[Post] = &[
    Post {
        author: "alice",
        author_name: "Alice",
        title: "Choosing a small stack",
        excerpt: "Why fewer moving parts make the first release easier to reason about.",
    },
    Post {
        author: "bob",
        author_name: "Bob",
        title: "Coffee and code",
        excerpt: "A short note on pacing long debugging sessions.",
    },
    Post {
        author: "carol",
        author_name: "Carol",
        title: "Type scales that survive translation",
        excerpt: "Line height and wrapping for languages with longer words.",
    },
    Post {
        author: "alice",
        author_name: "Alice",
        title: "Notes on local-first storage",
        excerpt: "What changes when the device owns the first copy of the data.",
    },
    Post {
        author: "bob",
        author_name: "Bob",
        title: "A quieter feed",
        excerpt: "Designing a timeline that does not need constant refresh.",
    },
    Post {
        author: "carol",
        author_name: "Carol",
        title: "Designing for right-to-left",
        excerpt: "Logical properties, mirrored icons, and the details that break first.",
    },
    Post {
        author: "alice",
        author_name: "Alice",
        title: "Weekly reading list",
        excerpt: "Five short pieces on protocols, typography, and focus.",
    },
];

/// Fixed pilot profiles (fictional content).
pub const PROFILES: &[Profile] = &[
    Profile {
        username: "alice",
        name: "Alice",
        bio: "Building small tools and reading too much.",
    },
    Profile {
        username: "bob",
        name: "Bob",
        bio: "Coffee, code, and long walks.",
    },
    Profile {
        username: "carol",
        name: "Carol",
        bio: "Design systems and typography.",
    },
];

/// Notification kind of one pilot entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    /// The actor liked the viewer's post.
    Like,
    /// The actor started following the viewer.
    Follow,
    /// The actor mentioned the viewer.
    Mention,
}

/// One pilot notification; the actor always references [`PROFILES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notification {
    /// Pilot profile that produced the notification.
    pub actor: &'static Profile,
    /// Sentence shape rendered by the content model.
    pub kind: NotificationKind,
}

/// Deterministic viewer of the authenticated shell slices.
///
/// The viewer/profile contract (`/api/auth/me`) is not part of
/// `artifacts/contracts` yet, so the own-profile route renders this fixed pilot
/// profile until that contract lands (P6-1 residual, recorded in
/// `documents/plan/p6_1_evidence.md`). It is a recorded non-production fixture,
/// not a second data path.
pub const VIEWER: &Profile = &PROFILES[0];

/// Fixed pilot notifications (fictional content, newest first).
pub const NOTIFICATIONS: &[Notification] = &[
    Notification {
        actor: &PROFILES[0],
        kind: NotificationKind::Like,
    },
    Notification {
        actor: &PROFILES[1],
        kind: NotificationKind::Follow,
    },
    Notification {
        actor: &PROFILES[2],
        kind: NotificationKind::Mention,
    },
];

/// All pilot notifications.
#[must_use]
pub fn notifications() -> &'static [Notification] {
    NOTIFICATIONS
}

/// The signed-in viewer of the shell slices.
#[must_use]
pub fn viewer() -> &'static Profile {
    VIEWER
}

/// Posts per pilot feed page.
pub const PAGE_SIZE: usize = 5;

/// Looks up a profile by its URL username.
#[must_use]
pub fn profile(username: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|profile| profile.username == username)
}

/// All posts written by `username`.
#[must_use]
pub fn posts_by(username: &str) -> Vec<&'static Post> {
    POSTS
        .iter()
        .filter(|post| post.author == username)
        .collect()
}

/// Profiles matching `query` on username, display name or bio.
///
/// An absent or blank query returns the whole directory; matching is ASCII
/// case-insensitive on the lowercase forms of both sides.
#[must_use]
pub fn search_profiles(query: Option<&str>) -> Vec<&'static Profile> {
    let needle = query.map(str::trim).unwrap_or("").to_lowercase();
    PROFILES
        .iter()
        .filter(|profile| {
            needle.is_empty()
                || [profile.username, profile.name, profile.bio]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&needle))
        })
        .collect()
}

/// Total number of feed pages (at least one).
#[must_use]
pub fn total_pages() -> usize {
    POSTS.len().div_ceil(PAGE_SIZE).max(1)
}

/// One page of posts; out-of-range pages yield an empty slice.
#[must_use]
pub fn page(page: usize) -> &'static [Post] {
    if page == 0 {
        return &[];
    }
    let start = (page - 1).saturating_mul(PAGE_SIZE);
    let end = start.saturating_add(PAGE_SIZE).min(POSTS.len());
    if start >= POSTS.len() {
        return &[];
    }
    &POSTS[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_and_posts_resolve_by_username() {
        let alice = profile("alice").expect("alice");
        assert_eq!(alice.name, "Alice");
        assert!(profile("nobody").is_none());
        assert_eq!(posts_by("alice").len(), 3);
        assert!(posts_by("nobody").is_empty());
    }

    #[test]
    fn profile_search_matches_name_username_and_bio() {
        assert_eq!(search_profiles(None).len(), PROFILES.len());
        assert_eq!(search_profiles(Some("   ")).len(), PROFILES.len());

        let alice = search_profiles(Some("ALI"));
        assert_eq!(alice.len(), 1);
        assert_eq!(alice[0].username, "alice");

        // Bio text is searchable and matching stays case-insensitive.
        let typography = search_profiles(Some("Typography"));
        assert_eq!(typography.len(), 1);
        assert_eq!(typography[0].username, "carol");

        assert!(search_profiles(Some("nobody")).is_empty());
    }

    #[test]
    fn the_viewer_is_a_pilot_profile_with_posts() {
        assert_eq!(viewer().username, "alice");
        assert!(profile(viewer().username).is_some());
        assert_eq!(posts_by(viewer().username).len(), 3);
    }

    #[test]
    fn notifications_reference_pilot_profiles() {
        assert_eq!(notifications().len(), 3);
        let usernames: Vec<&str> = notifications()
            .iter()
            .map(|notification| notification.actor.username)
            .collect();
        assert_eq!(usernames, vec!["alice", "bob", "carol"]);
        for notification in notifications() {
            assert!(profile(notification.actor.username).is_some());
        }
    }

    #[test]
    fn pages_are_bounded() {
        assert_eq!(total_pages(), 2);
        assert_eq!(page(1).len(), PAGE_SIZE);
        assert_eq!(page(2).len(), 2);
        assert!(page(3).is_empty());
        assert!(page(0).is_empty());
    }
}
