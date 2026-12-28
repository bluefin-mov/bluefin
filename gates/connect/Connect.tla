------------------------------ MODULE Connect ------------------------------
EXTENDS Naturals, FiniteSets
\* One owner, a new player, an independent guest, two resources and an
\* untrusted replica. Delivery can be delayed, repeated or reordered.
VARIABLES route, approved, paired, rights, pending, epoch, revoked, stale, live
vars == <<route, approved, paired, rights, pending, epoch, revoked, stale, live>>
All == {"movie", "music", "remote", "admin", "owner", "root"}
Libraries == {"movie", "music"}
Init == /\ route = FALSE /\ approved = FALSE /\ paired = FALSE
        /\ rights = {} /\ pending = {} /\ epoch = 0 /\ revoked = FALSE
        /\ stale = FALSE /\ live = {}
Connect == /\ ~route /\ route' = TRUE
           /\ UNCHANGED <<approved, paired, rights, pending, epoch, revoked, stale, live>>
Approve == /\ route /\ ~revoked /\ ~stale /\ approved' = TRUE
           /\ UNCHANGED <<route, paired, rights, pending, epoch, revoked, stale, live>>
Enroll == /\ approved /\ ~paired /\ ~revoked /\ ~stale /\ paired' = TRUE
          /\ UNCHANGED <<route, approved, rights, pending, epoch, revoked, stale, live>>
Share(x) == /\ x \in Libraries /\ ~revoked /\ ~stale
            /\ rights' = rights \cup {x}
            /\ UNCHANGED <<route, approved, paired, pending, epoch, revoked, stale, live>>
Queue(x) == /\ x \in rights /\ pending' = pending \cup {<<epoch,x>>}
            /\ UNCHANGED <<route, approved, paired, rights, epoch, revoked, stale, live>>
Deliver(p) == /\ p \in pending /\ pending' = pending \ {p}
              /\ live' = IF route /\ ~revoked /\ ~stale /\ p[1] = epoch /\ p[2] \in rights
                         THEN live \cup {p} ELSE live
              /\ UNCHANGED <<route, approved, paired, rights, epoch, revoked, stale>>
Withdraw(x) == /\ x \in rights /\ epoch < 2
               /\ rights' = rights \ {x} /\ epoch' = epoch + 1 /\ live' = {}
               /\ UNCHANGED <<route, approved, paired, pending, revoked, stale>>
Revoke == /\ ~revoked /\ revoked' = TRUE /\ live' = {} /\ rights' = {}
          /\ paired' = FALSE
          /\ UNCHANGED <<route, approved, pending, epoch, stale>>
Expire == /\ ~stale /\ stale' = TRUE /\ live' = {}
          /\ UNCHANGED <<route, approved, paired, rights, pending, epoch, revoked>>
Next == Connect \/ Approve \/ Enroll \/ Revoke \/ Expire
        \/ (\E x \in All : Share(x) \/ Queue(x) \/ Withdraw(x))
        \/ (\E p \in pending : Deliver(p)) \/ UNCHANGED vars
Safe == /\ paired => (approved /\ route /\ ~revoked)
        /\ rights \subseteq Libraries
        /\ \A p \in live : (route /\ ~revoked /\ ~stale /\ p[1] = epoch /\ p[2] \in rights)
=============================================================================
