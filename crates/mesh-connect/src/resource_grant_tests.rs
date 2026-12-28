use super::*;
fn subject(n: u8) -> Subject {
    Subject {
        account: [n; 32],
        endpoint: [n; 32],
    }
}
#[test]
fn pairwise_live_exact_scope_only() {
    let owner = subject(1);
    let peer = subject(2);
    let g = Grant {
        id: [4; 32],
        issuer: owner,
        subject: peer,
        resource: [5; 32],
        scope: Scope::StorageCapacity,
        generation: 1,
        not_before_ms: 10,
        expires_ms: 20,
    };
    let check = |record: Option<&Grant>, who, resource, scope, now, live| {
        authorize(record, owner, who, resource, scope, now, live)
    };
    let active = Liveness::Active { generation: 1 };
    assert!(check(Some(&g), peer, [5; 32], g.scope, 10, active));
    assert!(!check(None, peer, [5; 32], g.scope, 10, active));
    for who in [
        subject(3),
        Subject {
            endpoint: [3; 32],
            ..peer
        },
        Subject {
            account: [3; 32],
            ..peer
        },
    ] {
        assert!(!check(Some(&g), who, [5; 32], g.scope, 10, active));
    }
    for scope in [Scope::MediaRead, Scope::CatalogRead] {
        assert!(!check(Some(&g), peer, [5; 32], scope, 10, active));
    }
    for live in [
        Liveness::Unknown,
        Liveness::Revoked,
        Liveness::Active { generation: 2 },
    ] {
        assert!(!check(Some(&g), peer, [5; 32], g.scope, 10, live));
    }
    for now in [9, 20, u64::MAX] {
        assert!(!check(Some(&g), peer, [5; 32], g.scope, now, active));
    }
    assert!(!check(Some(&g), peer, [6; 32], g.scope, 10, active));
    let reshared = Grant {
        issuer: peer,
        subject: subject(3),
        ..g
    };
    assert!(!check(
        Some(&reshared),
        subject(3),
        [5; 32],
        g.scope,
        10,
        active
    ));
    let invalid = Grant { id: [0; 32], ..g };
    assert!(!check(Some(&invalid), peer, [5; 32], g.scope, 10, active));
}

#[test]
fn operation_tags_are_closed_and_every_cross_operation_combination_denies() {
    let owner = subject(1);
    let peer = Subject {
        endpoint: [2; 32],
        ..owner
    };
    let live = Liveness::Active { generation: 1 };
    let tags: Vec<_> = (0..=u8::MAX).filter_map(Scope::decode).collect();
    assert_eq!(tags.len(), 21);
    for &scope in &tags {
        assert_eq!(Some(scope), Scope::decode(scope as u8));
        let grant = Grant {
            id: [3; 32],
            issuer: owner,
            subject: peer,
            resource: [4; 32],
            scope,
            generation: 1,
            not_before_ms: 1,
            expires_ms: 2,
        };
        let guest = Grant {
            subject: subject(2),
            ..grant
        };
        assert_eq!(
            authorize(
                Some(&guest),
                owner,
                guest.subject,
                guest.resource,
                scope,
                1,
                live
            ),
            !matches!(
                scope.service(),
                Service::Account | Service::Device | Service::Remote
            )
        );
        for &requested in &tags {
            assert_eq!(
                authorize(
                    Some(&grant),
                    owner,
                    peer,
                    grant.resource,
                    requested,
                    1,
                    live
                ),
                requested == scope && scope != Scope::AccountOwner,
            );
        }
        assert_eq!(
            grant
                .permit::<RemoteInput>(owner, peer, grant.resource, 1, live)
                .is_some(),
            scope == Scope::RemoteInput
        );
        assert!(
            grant
                .permit::<RemoteInput>(owner, peer, grant.resource, 2, live)
                .is_none()
        );
        let own = Grant {
            subject: owner,
            ..grant
        };
        assert_eq!(
            own.permit::<AccountOwner>(owner, owner, grant.resource, 1, live)
                .is_some(),
            scope == Scope::AccountOwner
        );
        assert!(
            own.permit::<DeviceEnroll>(owner, owner, grant.resource, 1, live)
                .is_none()
        );
    }
}

#[test]
fn three_people_can_have_different_libraries_and_revoke_one_independently() {
    let owner = subject(1);
    let people = [subject(2), subject(3), subject(4)];
    let libraries = [[10; 32], [11; 32], [12; 32]];
    // Movies, music and TV. A separate catalog permission is needed for browsing.
    let selected = [
        [true, true, false],
        [false, true, false],
        [true, true, true],
    ];
    let mut grants = Vec::new();
    for (i, peer) in people.iter().enumerate() {
        for (j, resource) in libraries.iter().enumerate() {
            if selected[i][j] {
                grants.push(Grant {
                    id: [(10 * i + j + 1) as u8; 32],
                    issuer: owner,
                    subject: *peer,
                    resource: *resource,
                    scope: Scope::MediaRead,
                    generation: 1,
                    not_before_ms: 1,
                    expires_ms: 100,
                });
            }
        }
    }
    for withdrawn in [false, true] {
        for (i, peer) in people.iter().enumerate() {
            for (j, resource) in libraries.iter().chain([[13; 32]].iter()).enumerate() {
                let allows = |scope| {
                    grants.iter().any(|g| {
                        let live =
                            if withdrawn && g.subject == people[0] && g.resource == libraries[0] {
                                Liveness::Revoked
                            } else {
                                Liveness::Active { generation: 1 }
                            };
                        authorize(Some(g), owner, *peer, *resource, scope, 50, live)
                    })
                };
                assert_eq!(
                    allows(Scope::MediaRead),
                    j < 3 && selected[i][j] && !(withdrawn && i == 0 && j == 0)
                );
                for tag in 1..=u8::MAX {
                    if let Some(other) = Scope::decode(tag)
                        && other != Scope::MediaRead
                    {
                        assert!(!allows(other));
                    }
                }
            }
        }
    }
}
