------------------------------- MODULE Suffix -------------------------------
EXTENDS Naturals, FiniteSets
(* Two writers can each prepare one suffix from the current durable head.
   Each candidate is a contiguous signed path, possibly incomplete or on
   a different branch from its independently pinned target. An interruption
   before the append transaction commits discards the candidate.
   Model the account log separately from receiver library bindings. *)
Heads == 0..5
Writers == {1, 2}
Prefix(h) == CASE h = 0 -> {0}
               [] h \in {1,2} -> {0,h}
               [] h = 4 -> {0,2,4}
               [] OTHER -> {0,1,h}
(* Tip 5 is a valid account change on branch 1. Its offered policy swaps
   one viewer's library. The receiver must still compare the prior bindings. *)
Rights(h) == CASE h = 0 -> {"film","music"}
               [] h = 1 -> {"film"}
               [] h \in {2,5} -> {"music"}
               [] OTHER -> {}
VARIABLES db, pin, staged, mismatch
vars == <<db, pin, staged, mismatch>>
Init == /\ db = 0 /\ pin = 0 /\ mismatch = FALSE
        /\ staged = [w \in Writers |-> <<>>]
Stage(w,t,h) ==
    /\ staged[w] = <<>> /\ db \in Prefix(t) /\ db # t
    /\ db \in Prefix(h)
    /\ staged' = [staged EXCEPT ![w] = <<db,t,h>>]
    /\ UNCHANGED <<db, pin, mismatch>>
Discard(w) ==
    /\ staged' = [staged EXCEPT ![w] = <<>>]
    /\ UNCHANGED <<db, pin, mismatch>>
Commit(w) ==
    /\ staged[w] # <<>>
    /\ LET s == staged[w]
       IN /\ s[1] = db /\ s[2] = s[3]
          /\ db' = s[3] /\ mismatch' = (s[3] # s[2])
    /\ staged' = [staged EXCEPT ![w] = <<>>]
    /\ UNCHANGED pin
Publish(h) ==
    /\ h \in Prefix(db) /\ pin \in Prefix(h)
    /\ Rights(h) \subseteq Rights(pin)
    /\ pin' = h /\ UNCHANGED <<db, staged, mismatch>>
Next == (\E w \in Writers : Discard(w) \/ Commit(w)
         \/ (\E t,h \in Heads : Stage(w,t,h))) \/ (\E h \in Heads : Publish(h))
Spec == Init /\ [][Next]_vars
Coherent == ~mismatch /\ pin \in Prefix(db)
Descends == [][(db \in Prefix(db') /\ pin \in Prefix(pin'))]_vars
Subset == [][Rights(pin') \subseteq Rights(pin)]_vars
NoRace == ~(db = 1 /\ staged[2] = <<0,2,2>>)
NoSwap == ~(pin = 1 /\ db = 5)
NoRemoval == pin # 3
=============================================================================
