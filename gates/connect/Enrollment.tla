------------------------------ MODULE Enrollment ------------------------------
EXTENDS Naturals
(* One fresh request under a trusted account head. Signatures and distinct
   TLS exporters are ideal. The relay can replay and mix observed proofs,
   and can sign as itself on the hop. A session carries no resource grant. *)
Roles == {"admin","personal","player","server","browser"}
Inner == {"first","second"}
Proofs == {<<"member",c>> : c \in Inner} \cup {<<"relay","hop">>}
Kit == {"archive","credential"}
LocalCopy == {"publicRoot","history","memberSeed","installationSeed"}
VARIABLES signer, requested, role, known, session
vars == <<signer, requested, role, known, session>>
(* Even disclosure of either offline item alone must be insufficient. *)
Init == /\ signer="none" /\ requested="none" /\ role="none"
        /\ known \in (SUBSET Kit) \ {Kit} /\ session={}
Enroll(s,r) == /\ role="none" /\ s \in {"root","admin"}
               /\ (s="root" \/ r#"admin")
               /\ signer'=s /\ requested'=r /\ role'=r
               /\ known'=known \cup LocalCopy /\ UNCHANGED session
(* Abstract Root::recover under ideal encryption and independent custody. *)
Recover == /\ Kit \subseteq known /\ known'=known \cup {"rootSeed"}
           /\ UNCHANGED <<signer, requested, role, session>>
(* Account::authenticate verifies both signatures on the same transcript.
   Each proof records the signer and the exporter it signed. *)
Accept(d,i,c) == /\ role#"none" /\ d[1]="member" /\ i[1]="member"
                 /\ d[2]=c /\ i[2]=c
                 /\ session'={<<d,i,c>>}
                 /\ UNCHANGED <<signer, requested, role, known>>
Next == (\E s \in Roles \cup {"root"}, r \in Roles : Enroll(s,r))
        \/ (\E d,i \in Proofs, c \in Inner \cup {"hop"} : Accept(d,i,c))
        \/ Recover \/ UNCHANGED vars
Explicit == /\ role=requested
            /\ (role#"none" => signer \in {"root","admin"})
            /\ (role="admin" => signer="root")
Custody == role="player" => "rootSeed" \notin known
Bound == session \subseteq {<<<<"member",c>>,<<"member",c>>,c>> : c \in Inner}
===============================================================================
