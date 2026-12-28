----------------------------- MODULE Membership ----------------------------
EXTENDS Naturals, FiniteSets
\* Two candidate administrators, three distinct enrolled trustees, one
\* recovery and one revocation. Votes and proofs name the signing head.
\* The owner serializes commits. Transport can duplicate or delay delivery.
VARIABLES head, revoked, votes, replacement, queued, active
vars == <<head, revoked, votes, replacement, queued, active>>
Trustees == {1,2,3}
Candidates == {"a","b"}
Init == /\ head = 0 /\ revoked = FALSE /\ replacement = "none"
        /\ votes = {} /\ queued = {} /\ active = {}
Vote(t,c) == /\ replacement = "none" /\ t \in Trustees /\ ~(revoked /\ t=1)
             /\ votes' = votes \cup {<<head,t,c>>}
             /\ UNCHANGED <<head, revoked, replacement, queued, active>>
Quorum(c) == Cardinality({t \in Trustees : <<head,t,c>> \in votes}) >= 2
Recover(c) == /\ replacement = "none" /\ Quorum(c)
              /\ replacement' = c /\ head' = head + 1 /\ active' = {}
              /\ UNCHANGED <<revoked, votes, queued>>
Revoke == /\ ~revoked /\ replacement = "none" /\ revoked' = TRUE
          /\ head' = head + 1 /\ active' = {}
          /\ UNCHANGED <<replacement, votes, queued>>
\* The original device is trustee 1. A replacement must sign a new
\* session transcript. Old queued proofs remain in the network.
Member == IF replacement = "none" THEN "old" ELSE replacement
Prove == /\ (~revoked \/ replacement # "none")
         /\ queued' = queued \cup {<<head,Member>>}
         /\ UNCHANGED <<head, revoked, votes, replacement, active>>
Deliver(p) == /\ p \in queued /\ p[1] = head
              /\ active' = {p}
              /\ UNCHANGED <<head, revoked, votes, replacement, queued>>
Next == (\E t \in Trustees, c \in Candidates : Vote(t,c))
        \/ (\E c \in Candidates : Recover(c))
        \/ (\E p \in queued : Deliver(p)) \/ Revoke \/ Prove \/ UNCHANGED vars
Current == /\ (\A p \in active : p = <<head,Member>> /\ (~revoked \/ Member # "old"))
           /\ (replacement # "none" =>
               Cardinality({t \in Trustees : <<head-1,t,replacement>> \in votes
                 /\ ~(revoked /\ t=1)}) >= 2)
=============================================================================
