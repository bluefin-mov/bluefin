----------------------------- MODULE Playback -----------------------------
EXTENDS Naturals, FiniteSets
\* Bounded reference protocol. Three stream generations and a pool of two frame slots.
\* A decoder callback may still be outstanding after a stop or a revocation.
VARIABLES gen, phase, allowed, room, held, displayed, free, reason
vars == <<gen, phase, allowed, room, held, displayed, free, reason>>
Init == /\ gen = 0 /\ phase = "ready" /\ allowed = TRUE /\ room = TRUE
        /\ held = {} /\ displayed = 0 /\ free = 2 /\ reason = "none"
Start == /\ phase \in {"ready","complete","retry"} /\ allowed /\ gen < 3
         /\ gen' = gen + 1 /\ phase' = "active" /\ reason' = "none"
         /\ UNCHANGED <<allowed, room, held, displayed, free>>
Borrow == /\ phase = "active" /\ free > 0 /\ gen \notin held
          /\ held' = held \cup {gen} /\ free' = free - 1
          /\ UNCHANGED <<gen, phase, allowed, room, displayed, reason>>
Return(t) == /\ t \in held /\ held' = held \ {t} /\ free' = free + 1
             /\ displayed' = IF phase = "active" /\ t = gen THEN t ELSE displayed
             /\ UNCHANGED <<gen, phase, allowed, room, reason>>
Stop(cause) == /\ phase = "active" /\ reason' = cause /\ phase' = "retiring"
               /\ displayed' = 0 /\ room' = room
               /\ UNCHANGED <<gen, allowed, held, free>>
Timeout == /\ phase = "retiring" /\ phase' = "uncertain"
           /\ UNCHANGED <<gen, allowed, room, held, displayed, free, reason>>
Ack == /\ phase \in {"retiring","uncertain"}
       /\ phase' = IF reason = "ended" THEN "complete" ELSE "retry"
       /\ UNCHANGED <<gen, allowed, room, held, displayed, free, reason>>
Revoke == /\ allowed /\ allowed' = FALSE /\ phase' = "closed"
          /\ displayed' = 0 /\ room' = FALSE
          /\ UNCHANGED <<gen, held, free, reason>>
Next == Start \/ Borrow \/ (\E t \in held : Return(t)) \/ Stop("ended")
        \/ Stop("error") \/ Timeout \/ Ack \/ Revoke
        \/ (phase = "closed" /\ held = {} /\ UNCHANGED vars)
Safe == /\ room = allowed
        /\ (displayed = 0 \/ (allowed /\ phase = "active" /\ displayed = gen))
        /\ (phase = "complete" => reason = "ended")
        /\ free \in 0..2 /\ free + Cardinality(held) = 2
        /\ held \subseteq 1..gen
        /\ (~allowed => phase = "closed")
=============================================================================
