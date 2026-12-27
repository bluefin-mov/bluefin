//! Scalar decisions shared by the library matcher and its proof harness.
//! A recording code is corroborating evidence. It never overrides a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    Rejected,
    Metadata,
    Recording,
}

pub fn evidence(
    title: bool,
    artists: bool,
    edition: bool,
    explicit: bool,
    duration: bool,
    code: Option<bool>,
) -> Evidence {
    if !title || !artists || !edition || !explicit || !duration {
        return Evidence::Rejected;
    }
    match code {
        Some(false) => Evidence::Rejected,
        None => Evidence::Metadata,
        Some(true) => Evidence::Recording,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Missing,
    Unique(usize),
    Ambiguous,
}

/// Fold candidate positions without an order-dependent first-match fallback.
pub fn select(current: Selection, index: usize, eligible: bool) -> Selection {
    if !eligible {
        return current;
    }
    match current {
        Selection::Missing => Selection::Unique(index),
        Selection::Unique(_) | Selection::Ambiguous => Selection::Ambiguous,
    }
}

/// Ambiguity at the stronger level must not fall back to a weaker match.
pub fn preferred(recording: Selection, metadata: Selection) -> Selection {
    match recording {
        Selection::Missing => metadata,
        _ => recording,
    }
}
