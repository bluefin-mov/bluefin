------------------------------- MODULE Receiver -------------------------------
EXTENDS Naturals, FiniteSets
(* One independently authenticated branch. Signatures and the pin store are
   trusted. 4 represents an unrelated higher-sequence tip, never a successor.
   Clock ticks model lease expiry, with no bound on network delivery. *)
Valid == 0..3
Browser == {"browserFilm","browserMusic"}
Player == {"playerFilm"}
All == Browser \cup Player \cup {"private","desktop","admin"}
Rights(i) == CASE i=0 -> Player [] i=1 -> Browser \cup Player
                  [] i=2 -> Player \cup {"browserMusic"} [] i=3 -> Player
                  [] OTHER -> All
VARIABLES tip, pending, db, staged, consent, pin, image, ready, live, age, crashed
vars == <<tip,pending,db,staged,consent,pin,image,ready,live,age,crashed>>
Init == /\ tip=0 /\ pending=0 /\ db=0 /\ staged=0 /\ consent=FALSE
        /\ pin=0 /\ image=0 /\ ready=TRUE /\ live={} /\ age=0 /\ crashed=FALSE
Begin == /\ pending=tip /\ tip<3 /\ pending'=tip+1
         /\ consent'=TRUE
         /\ UNCHANGED <<tip,db,staged,pin,image,ready,live,age,crashed>>
Commit == /\ pending=tip+1 /\ db=tip /\ consent /\ db'=pending
          /\ UNCHANGED <<tip,pending,staged,consent,pin,image,ready,live,age,crashed>>
Stage == /\ db=pending /\ staged'=db
         /\ UNCHANGED <<tip,pending,db,consent,pin,image,ready,live,age,crashed>>
Publish == /\ staged=pending /\ tip'=pending
           /\ UNCHANGED <<pending,db,staged,consent,pin,image,ready,live,age,crashed>>
(* A trusted external activation is required for the initial expansion.
   Later live updates may remove existing bindings only. *)
Advance(i) == /\ i \in Valid /\ i<=tip /\ i>pin
              /\ (pin=0 \/ Rights(i) \subseteq Rights(pin))
              /\ image'=i /\ pin'=i /\ ready'=TRUE
              /\ live'=live \cap Rights(i)
              /\ UNCHANGED <<tip,pending,db,staged,consent,age,crashed>>
Restore(i) == /\ image'=i /\ ready'=FALSE /\ live'={} /\ crashed'=TRUE
              /\ UNCHANGED <<tip,pending,db,staged,consent,pin,age>>
Activate == /\ ~ready /\ image=pin /\ ready'=TRUE
            /\ UNCHANGED <<tip,pending,db,staged,consent,pin,image,live,age,crashed>>
Open(g) == /\ ready /\ g \in Rights(image) /\ age<2 /\ live'=live \cup {g}
           /\ UNCHANGED <<tip,pending,db,staged,consent,pin,image,ready,age,crashed>>
Tick == /\ age<2 /\ age'=age+1 /\ live'=IF age'=2 THEN {} ELSE live
        /\ UNCHANGED <<tip,pending,db,staged,consent,pin,image,ready,crashed>>
Next == Begin \/ Commit \/ Stage \/ Publish \/ Activate \/ Tick
        \/ (\E i \in 0..4 : Restore(i) \/ Advance(i)) \/ (\E g \in All : Open(g))
Spec == Init /\ [][Next]_vars
Safe == /\ tip<=staged /\ staged<=db /\ db<=pending /\ pending<=tip+1
        /\ (pending>0 => consent) /\ pin<=tip /\ (ready => image=pin)
        /\ live \subseteq Rights(pin) /\ live \subseteq (Browser \cup Player)
        /\ ((age=2 \/ ~ready) => live={})
        /\ (pin>=2 => "browserFilm" \notin live) /\ (pin=3 => live \subseteq Player)
        /\ (live \cap Browser # {} => consent)
==============================================================================
