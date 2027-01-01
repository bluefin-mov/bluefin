----------------------------- MODULE Admission -----------------------------
EXTENDS Naturals
(* One account, two installations, two inner channel labels and one
   forwarding hop. Signatures are abstract facts. The network can deliver
   either proof slot independently, including material from another account
   or head. A hop proof is available only under the hop's own identity.
   Model one admission attempt per head and a concurrent withdrawal of the player. *)
Members == {"browser", "player"}
Peers == Members \cup {"forwarder"}
Inner == {1, 2}
Roles == {"device", "installation"}
Signed == {<<k, a, h, m, b>> :
             k \in Roles, a \in {"local", "other"}, h \in {1, 2},
             m \in Members, b \in Inner}
Messages == Signed \cup {<<k,"local",1,"forwarder",0>> : k \in Roles}

VARIABLES tip, pending, checked, live, observed
vars == <<tip, pending, checked, live, observed>>
Init == /\ tip = 1 /\ observed = {} /\ pending = <<>> /\ checked = <<>> /\ live = <<>>
Open(peer, binding) ==
    /\ pending = <<>> /\ checked = <<>> /\ live = <<>>
    /\ pending' = <<peer, binding, tip>>
    /\ UNCHANGED <<tip, checked, live, observed>>

(* Account::authenticate checks the selected installation, current role
   and both proof domains over the same account/head/member/exporter. *)
Verify(d, i) ==
    /\ pending # <<>> /\ checked = <<>>
    /\ LET peer == pending[1]
           b == pending[2]
           h == pending[3]
           m == d[4]
       IN /\ m \in Members /\ (h = 1 \/ m # "player")
          /\ peer = m
          /\ d[1] = "device" /\ i[1] = "installation"
          /\ d[2] = "local" /\ i[2] = "local"
          /\ d[3] = h /\ i[3] = h
          /\ i[4] = m
          /\ d[5] = b /\ i[5] = b
    /\ checked' = <<pending, d, i>>
    /\ UNCHANGED <<tip, pending, live, observed>>

(* The receiver compares the snapshot again after asynchronous work.
   A new admission and a withdrawal linearize in either order. *)
Publish ==
    /\ checked # <<>> /\ pending[3] = tip
    /\ live' = checked /\ checked' = <<>> /\ pending' = <<>>
    /\ UNCHANGED <<tip, observed>>
Withdraw ==
    /\ tip = 1 /\ tip' = 2 /\ live' = <<>>
    /\ UNCHANGED <<pending, checked, observed>>

(* Model selection of the application stream, conditional on separate
   resource authorization. Labels identify channels. Wire.io on
   a forwarded connection must use the nested stream. Under an ideal private
   channel only the hop (label 0) is readable by the forwarding peer. *)
Send ==
    /\ live # <<>>
    /\ LET bound == live[1][2]
           layer == bound
       IN observed' = observed \cup {<<tip, bound, layer>>}
    /\ UNCHANGED <<tip, pending, checked, live>>
Next == (\E p \in Peers, b \in Inner \cup {0} : Open(p, b))
        \/ (\E d, i \in Messages : Verify(d, i))
        \/ Publish \/ Send \/ Withdraw \/ UNCHANGED vars

(* Independent specification of allowable effects, including non-vacuity
   probes in the runner for each member and a fresh browser reconnect. *)
Good(h) == {<<<<m,b,h>>, <<"device","local",h,m,b>>,
                       <<"installation","local",h,m,b>>>> :
              m \in IF h = 1 THEN Members ELSE {"browser"}, b \in Inner}
Admitted == live = <<>> \/ live \in Good(tip)
InnerOnly == \A r \in observed : r[3] \in Inner /\ r[3] = r[2]
NoPlayer == live = <<>> \/ live[1][1] # "player"
NoStaleCheck == checked = <<>> \/ checked[1][3] = tip
NoRejoin == ~(<<1,1,1>> \in observed /\ <<2,2,2>> \in observed)
=============================================================================
