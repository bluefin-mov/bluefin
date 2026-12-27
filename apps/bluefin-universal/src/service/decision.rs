//! Terminal decoder events are not disjoint on every backend. An error
//! dominates EOF, and even a clean EOF cannot transfer an unretired output.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Retirement {
    Superseded,
    CleanupPending,
    Failed,
    Advance,
    Complete,
}

pub(crate) fn retire(
    eof: bool,
    failed: bool,
    current: bool,
    acknowledged: bool,
    successor: bool,
) -> Retirement {
    if !current {
        Retirement::Superseded
    } else if !acknowledged {
        Retirement::CleanupPending
    } else if failed || !eof {
        Retirement::Failed
    } else if successor {
        Retirement::Advance
    } else {
        Retirement::Complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_never_wins_over_an_error_or_superseding_play() {
        assert_eq!(retire(true, true, true, true, true), Retirement::Failed);
        assert_eq!(
            retire(true, false, false, true, true),
            Retirement::Superseded
        );
        assert_eq!(
            retire(true, false, true, false, false),
            Retirement::CleanupPending
        );
        assert_eq!(retire(true, false, true, true, false), Retirement::Complete);
        assert_eq!(retire(true, false, true, true, true), Retirement::Advance);
    }
}
