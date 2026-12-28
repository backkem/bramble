//! The rule: who may do what, from where.

/// Who is asking, as the box knows it once the signature is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Who<'a> {
    /// The mesh's owner: signed with the owner key.
    Owner,
    /// An app's replica: signed with the key its box issued it, for the app's bucket.
    App {
        /// The one bucket the key is for, the bucket named as the app.
        bucket: &'a str,
    },
    /// One of the box's own services, known by the port it is plugged in at, which the core said it
    /// stands for (the workbench, decision 0104). It signs nothing.
    Service {
        /// Its name in scope `system`.
        name: &'a str,
    },
    /// Nobody known: no signature.
    Anyone,
}

/// Where a request came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reach {
    /// The LAN: a device of the household's network (or the box's own console's tools).
    Lan,
    /// The app network: a replica on this box's app segment.
    Apps,
}

/// What a request does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Act<'a> {
    /// `GET`, `HEAD` or a listing, in `bucket`.
    Read {
        /// The bucket read.
        bucket: &'a str,
        /// The object's key within the bucket; for a listing, its prefix.
        key: &'a str,
    },
    /// `PUT` or `DELETE`, in `bucket`.
    Write {
        /// The bucket written.
        bucket: &'a str,
        /// The object's key within the bucket.
        key: &'a str,
    },
    /// `PUT` of an image under its own hash (decision 0070): it takes the place of nothing.
    Bring,
    /// Read or change desired state: apply, delete or ask the status of an app.
    Desire,
}

/// The bucket of app places (decisions 0046 and 0047): `<app>-<commit>/`, the pointer
/// `<app>.pointer` and its records `<app>.loaded/…`, `<app>.trying/…`, `<app>.good`,
/// `<app>-<commit>.failed`.
pub const PLACES: &str = "apps";

/// Whether `who`, reaching the box from `reach`, may do `act`.
///
/// - The owner may do anything.
/// - An app's key reads and writes its own bucket, the bucket named as the app, and in the
///   bucket [`PLACES`] the keys that start with `<app>.` or `<app>-`: its own places, pointer
///   and records (decision 0052, its addendum). Nothing else.
/// - Anyone may read from the LAN; nobody unsigned may write, or change desired state, and
///   nothing unsigned is served to the app network.
/// - One of the box's own services may do nothing by this rule: what it may, an
///   [`AppGrant`](crate::AppGrant) says.
pub fn allows(who: Who<'_>, reach: Reach, act: Act<'_>) -> bool {
    match (who, act) {
        (Who::Owner, _) => true,
        (Who::App { bucket: app }, Act::Read { bucket, key } | Act::Write { bucket, key }) => {
            bucket == app || (bucket == PLACES && is_place_of(app, key))
        }
        (Who::App { .. }, Act::Desire | Act::Bring) | (Who::Service { .. }, _) => false,
        (Who::Anyone, Act::Read { .. }) => reach == Reach::Lan,
        (Who::Anyone, _) => false,
    }
}

/// Whether `key` in [`PLACES`] is one of `app`'s: it starts with `<app>.` or `<app>-`.
fn is_place_of(app: &str, key: &str) -> bool {
    !app.is_empty()
        && key
            .strip_prefix(app)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('-'))
}
