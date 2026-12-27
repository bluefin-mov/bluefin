//! Display policy for exact copies of the same recording. Callers resolve
//! playability and scope favorites to the active profile before ranking rows.

/// Declaration order is the playback preference, best first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Source {
    AppleMusic,
    Nas,
    Device,
    Other,
}

/// An unavailable copy has no rank. Keep the first row when priorities tie.
pub(super) fn prefer(current: Option<Source>, candidate: Option<Source>) -> bool {
    candidate.is_some_and(|next| current.is_none_or(|old| next < old))
}

/// An explicit local choice takes precedence over the provider's star.
/// With no local choice, only a confirmed provider favorite is visible.
pub(super) fn favorite_visible(song: bool, local: Option<bool>, provider: Option<bool>) -> bool {
    song && local.or(provider) == Some(true)
}

/// Toggle a granted song without writing to the provider. A negative
/// override is only needed when the provider would otherwise show a star.
pub(super) fn next_favorite(local: Option<bool>, provider: Option<bool>) -> Option<bool> {
    let selected = !favorite_visible(true, local, provider);
    (selected || provider == Some(true)).then_some(selected)
}

#[cfg(test)]
mod tests {
    use super::{Source::*, favorite_visible, next_favorite, prefer};

    #[test]
    fn playable_copies_keep_the_first_at_the_highest_priority() {
        let mut selected = None;
        for source in [Some(Other), Some(Device), None, Some(Nas), Some(AppleMusic)] {
            if prefer(selected, source) {
                selected = source;
            }
        }
        assert_eq!(selected, Some(AppleMusic));
        assert!(!prefer(selected, Some(AppleMusic)));
        assert!(!prefer(Some(Nas), None));
        assert!(!prefer(Some(Nas), Some(Device)));
        assert!(!prefer(None, None));
    }

    #[test]
    fn a_provider_star_can_be_hidden_and_restored_locally() {
        let hidden = next_favorite(None, Some(true));
        assert_eq!(hidden, Some(false));
        assert_eq!(next_favorite(hidden, Some(true)), Some(true));
        assert_eq!(next_favorite(Some(true), None), None);
    }

    #[test]
    fn only_a_positive_song_favorite_is_visible() {
        assert!(!favorite_visible(false, Some(true), Some(true)));
        assert!(!favorite_visible(true, None, None));
        assert!(!favorite_visible(true, None, Some(false)));
        assert!(favorite_visible(true, Some(true), Some(false)));
        assert!(favorite_visible(true, None, Some(true)));
        assert!(!favorite_visible(true, Some(false), Some(true)));
    }
}
