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
            matches!(
                scope.service(),
                Service::Library | Service::Network | Service::Storage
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
                requested == scope
                    && !matches!(scope, Scope::AccountOwner | Scope::PrivateFileRead),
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
        let valid = if scope == Scope::DeviceEnroll {
            &grant
        } else {
            &own
        };
        let who = valid.subject;
        let check = |record, state| authorize(record, owner, who, grant.resource, scope, 1, state);
        assert!(check(Some(valid), live));
        assert!(!check(None, live));
        assert!(!check(Some(valid), Liveness::Unknown));
        assert_eq!(
            guest
                .permit::<NetworkConnect>(owner, guest.subject, guest.resource, 1, live)
                .is_some(),
            scope == Scope::NetworkConnect
        );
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
fn private_file_read_requires_the_exact_live_owner() {
    let owner = subject(1);
    let grant = Grant {
        id: [3; 32],
        issuer: owner,
        subject: owner,
        resource: [4; 32],
        scope: Scope::PrivateFileRead,
        generation: 1,
        not_before_ms: 1,
        expires_ms: 2,
    };
    let live = Liveness::Active { generation: 1 };
    let read = |g: Grant, state| {
        g.permit::<PrivateFileRead>(owner, g.subject, grant.resource, 1, state)
            .is_some()
    };
    assert!(read(grant, live));
    assert!(!read(grant, Liveness::Revoked));
    assert!(!read(grant, Liveness::Active { generation: 2 }));
    let mut other_device = grant;
    other_device.subject.endpoint = [2; 32];
    assert!(!read(other_device, live));
    let mut other_account = grant;
    other_account.subject.account = [2; 32];
    assert!(!read(other_account, live));
    for scope in (0..=u8::MAX).filter_map(Scope::decode) {
        assert_eq!(
            read(Grant { scope, ..grant }, live),
            scope == Scope::PrivateFileRead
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

#[test]
fn library_grants_cannot_issue_administration_permits() {
    fn check<O: Operation>(admin_scope: Scope) {
        let owner = subject(1);
        let guest = subject(2);
        let player = Subject {
            endpoint: [2; 32],
            ..owner
        };
        let resource = [4; 32];
        let live = Liveness::Active { generation: 1 };
        let grant = |subject, scope| Grant {
            id: [3; 32],
            issuer: owner,
            subject,
            resource,
            scope,
            generation: 1,
            not_before_ms: 1,
            expires_ms: 2,
        };
        let permits =
            |g: &Grant, peer, state| g.permit::<O>(owner, peer, resource, 1, state).is_some();

        // Keep identity, resource and lifetime valid so only the operation differs.
        for peer in [player, guest] {
            for scope in [
                Scope::CatalogRead,
                Scope::MediaRead,
                Scope::MediaDownload,
                Scope::MediaModify,
                Scope::LibraryShare,
            ] {
                let media = grant(peer, scope);
                let allowed = authorize(Some(&media), owner, peer, resource, scope, 1, live);
                assert!(allowed, "expected a working {scope:?} grant");
                assert!(
                    !permits(&media, peer, live),
                    "{scope:?} granted {admin_scope:?}"
                );
            }
        }

        // Only an independent, current grant for the exact endpoint can succeed.
        let admin = grant(player, admin_scope);
        assert!(permits(&admin, player, live));
        assert!(!permits(&admin, owner, live));
        assert!(!permits(&admin, player, Liveness::Unknown));
        assert!(!permits(&admin, player, Liveness::Revoked));
        assert!(!permits(&admin, player, Liveness::Active { generation: 2 }));
        assert!(!permits(&grant(guest, admin_scope), guest, live));
    }

    check::<AccountAdmin>(Scope::AccountAdmin);
    check::<RemoteAdmin>(Scope::RemoteAdmin);
}

#[test]
fn every_typed_consumer_requires_its_own_live_operation() {
    // authorize() and the typed adapters are separate interfaces. Bind each
    // consumer to an independent wire number, including positive controls.
    fn check<O: Operation>(tag: u8) {
        let owner = subject(1);
        let sibling = Subject {
            endpoint: [2; 32],
            ..owner
        };
        let grant = Grant {
            id: [3; 32],
            issuer: owner,
            subject: sibling,
            resource: [4; 32],
            scope: Scope::decode(tag).unwrap(),
            generation: 2,
            not_before_ms: 10,
            expires_ms: 20,
        };
        let live = Liveness::Active { generation: 2 };
        for (peer, allowed) in [
            (owner, tag != 3),
            (sibling, !matches!(tag, 1 | 18)),
            (subject(3), matches!(tag, 5..=9 | 16 | 17)),
        ] {
            let grant = Grant {
                subject: peer,
                ..grant
            };
            let permits = |record: Grant, now, status| {
                record
                    .permit::<O>(owner, peer, grant.resource, now, status)
                    .map(|permit| permit.resource())
            };
            for scope in (1..=21).map(|n| Scope::decode(n).unwrap()) {
                assert_eq!(
                    permits(Grant { scope, ..grant }, 10, live),
                    (allowed && scope == grant.scope).then_some(grant.resource),
                    "operation {tag} with {scope:?}"
                );
            }
            assert_eq!(permits(grant, 19, live).is_some(), allowed);
            assert_eq!(permits(grant, 9, live), None);
            assert_eq!(permits(grant, 20, live), None);
            for status in [
                Liveness::Unknown,
                Liveness::Revoked,
                Liveness::Active { generation: 1 },
                Liveness::Active { generation: 3 },
            ] {
                assert_eq!(permits(grant, 10, status), None);
            }
        }
    }

    check::<AccountOwner>(1);
    check::<AccountAdmin>(2);
    check::<DeviceEnroll>(3);
    check::<DeviceRevoke>(4);
    check::<CatalogRead>(5);
    check::<MediaRead>(6);
    check::<MediaDownload>(7);
    check::<MediaModify>(8);
    check::<LibraryShare>(9);
    check::<RemoteView>(10);
    check::<RemoteInput>(11);
    check::<RemoteClipboard>(12);
    check::<RemoteFileRead>(13);
    check::<RemoteFileTransfer>(14);
    check::<RemoteAdmin>(15);
    check::<NetworkConnect>(16);
    check::<StorageCapacity>(17);
    check::<PrivateFileRead>(18);
    check::<RemoteAudio>(19);
    check::<AppPreview>(20);
    check::<AppControl>(21);
}
