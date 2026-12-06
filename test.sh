#!/usr/bin/env bash
set -u
D=${D:-$HOME/ehiko-demo}
S=127.0.0.1:7070
R=127.0.0.1:7071
export EHIKO_ARGON2_KIB=1024
as() { local u=$1; shift; (cd "$D/$u" && EHIKO_HOME="$D/.$u" EHIKO_PASSWORD="pass-$u-123" ehiko "$@") 2>&1; }
step() { echo; echo "### $*"; }
command -v ehiko >/dev/null || { echo "ehiko not found on PATH — run: cargo install --path ."; exit 1; }
rm -rf "$D"; mkdir -p "$D"/{alice,bob,carol,dave}
wait_port() { for _ in $(seq 1 150); do (echo > "/dev/tcp/${1%:*}/${1#*:}") 2>/dev/null && return 0; sleep 0.2; done; echo "nothing listening on $1 — see $D/server.log"; exit 1; }

ehiko serve --data "$D/srv" --listen $S --org acme --block-ms 300 > "$D/server.log" 2>&1 &
ehiko relay --listen $R --server $S > "$D/relay.log" 2>&1 &
trap 'kill $(jobs -p) 2>/dev/null' EXIT
wait_port $S
wait_port $R

step 1 start, changes, compare, record, amend, history
as alice start . --account alice
mkdir -p "$D/alice/src/payments"
echo hello > "$D/alice/README.md"
echo 'fn charge() {}' > "$D/alice/src/payments/card.rs"
printf '*                everyone  everyone  1\nsrc/payments/**  payments  payments  2\nehiko.policy     admins    admins    2\n' > "$D/alice/ehiko.policy"
as alice changes
as alice record -m "Initial import"
echo "hello world" > "$D/alice/README.md"
as alice compare
as alice record -m "Say world"
echo "hello world!" > "$D/alice/README.md"
as alice record --amend -m "Say world!"
as alice history

step 2 branch, switch, combine, conflicts, move, copy-change, reverse
as alice branch side
as alice switch side
echo "side line" >> "$D/alice/README.md"; as alice record -m "Side edit"
as alice switch main
echo 'fn ui() {}' > "$D/alice/src/ui.rs"; as alice record -m "Add ui"
as alice combine side
as alice branch c1
as alice switch c1
echo "c1 version" > "$D/alice/src/ui.rs"; as alice record -m "c1 ui"
as alice switch main
echo "main version" > "$D/alice/src/ui.rs"; as alice record -m "main ui"
as alice combine c1
cat "$D/alice/src/ui.rs"
as alice combine --abort
as alice combine c1
echo "merged version" > "$D/alice/src/ui.rs"; as alice record -m "Combine c1"
as alice branch topic
as alice switch topic
echo t1 > "$D/alice/t1.txt"; as alice record -m "Topic 1"
echo t2 > "$D/alice/t2.txt"; as alice record -m "Topic 2"
as alice switch main
echo clash > "$D/alice/t1.txt"; as alice record -m "Main adds t1"
as alice switch topic
as alice move main
echo resolved > "$D/alice/t1.txt"
as alice move --continue
as alice history -n 3
as alice switch main
as alice copy-change topic
as alice reverse @
as alice branch

step 3 discard, undo
echo precious > "$D/alice/keep.txt"
as alice discard
as alice undo
cat "$D/alice/keep.txt"
as alice discard
as alice undo --list

step 4 register, connect, founding send
as alice register alice --server $S
as alice connect $S --relay $R
as alice send --to main

step 5 members, admin approvals, auditors
for u in bob carol dave; do as $u register $u --server $S; done
as alice members
as alice admin add bob --groups admins,payments
as alice admin threshold 2
as alice admin add carol --groups payments
as alice update
as bob copy $S . --relay $R
as bob admin pending
as bob admin approve "$(as bob admin pending | awk 'NR==1{print $1}')"
as alice admin add dave --groups payments
as bob admin approve "$(as bob admin pending | awk 'NR==1{print $1}')"
as alice update
as carol copy $S . --relay $R
as dave copy $S . --relay $R
as alice admin auditors alice,bob --threshold 2
as bob admin approve "$(as bob admin pending | awk 'NR==1{print $1}')"
as alice update
as bob update
as alice members

step 6 proposals and anonymous approval
echo "hello from bob" > "$D/bob/README.md"
as bob record -m "Bob edits readme"
as bob send --to main
as bob approve @
P=$(as carol review | grep -m1 -oE "^  #[0-9]+  [0-9a-f]{12}" | awk '{print $2}')
as carol approve $P
as carol approve $P
as alice update
as dave branch idea
as dave switch idea
echo idea > "$D/dave/idea.txt"; as dave record -m "An idea"
as dave send
as carol update
as carol history -n 1 server/idea

step 7 path policy
echo 'fn charge() { 1 }' > "$D/alice/src/payments/card.rs"; as alice record -m "Alice touches payments"
as alice send --to main
as alice undo
as alice discard
as carol update
echo 'fn charge() { 2 }' > "$D/carol/src/payments/card.rs"; as carol record -m "Payments v2"
as carol send --to main
P2=$(as bob review | grep -m1 -oE "^  #[0-9]+  [0-9a-f]{12}" | awk '{print $2}')
as bob approve $P2
as bob approve $P2
as alice approve $P2
as dave approve $P2

step 8 comments, pseudonyms, likes
as carol update
echo doc > "$D/carol/doc.md"; as carol record -m "Docs"; as carol send --to main
P3=$(as dave review | grep -m1 -oE "^  #[0-9]+  [0-9a-f]{12}" | awk '{print $2}')
as dave comment $P3 "Looks good"
as bob comment $P3 "Needs a test?"
C=$(as dave review | grep -oE "c:[0-9a-f]{8}" | head -1)
as dave comment $C "Fair point, will add"
as alice like $C
as alice like $P3
as alice review

step 9 logged unmasking
as alice review --ids
EID=$(as alice review --ids | grep -E "^  [0-9a-f]{8}  comment" | tail -1 | awk '{print $1}')
as alice audit request $EID --reason "report #7"
REQ=$(as alice review | grep -oE "^  \[[0-9a-f]{8}\]" | tail -1 | tr -d ' []')
as alice audit approve $REQ
as bob audit approve $REQ
as carol review

step 10 removal and key rotation
as alice admin remove dave
as bob admin approve "$(as bob admin pending | awk 'NR==1{print $1}')"
as alice update
as carol comment $P3 "after dave left"
as dave review | grep -c "after dave left"
as bob review | grep "after dave left"

step 11 logout, login, wrong password, recovery
CODE=$(cd "$D/carol" && EHIKO_HOME="$D/.carol" ehiko recovery-code 2>/dev/null)
echo "recovery code length: ${#CODE}"
as carol logout
(cd "$D/carol" && EHIKO_HOME="$D/.carol" EHIKO_PASSWORD=wrong-pass-1 ehiko login carol --server $S 2>&1)
as carol login carol --server $S
(cd "$D/carol" && EHIKO_HOME="$D/.carol" EHIKO_PASSWORD=new-pass-999 ehiko recover carol --server $S --key "$CODE" 2>&1)
(cd "$D/carol" && EHIKO_HOME="$D/.carol" EHIKO_PASSWORD=new-pass-999 ehiko login carol --server $S 2>&1)

step 12 cover traffic
(cd "$D/bob" && EHIKO_HOME="$D/.bob" exec ehiko cover) > "$D/cover.log" 2>&1 &
COV=$!
sleep 2
as bob comment $P3 "sent under cover"
sleep 2; kill $COV; cat "$D/cover.log"

step 13 fork detection
H=$(as bob heads | head -1); echo "$H"
as carol witness "$H"

step 14 local model helper
if curl -s 127.0.0.1:11434 >/dev/null 2>&1; then
  echo "greetings" >> "$D/carol/README.md"
  as carol assist title
  as carol record --draft --yes
  as carol assist paraphrase "lol this is totally fine imo!!!"
  as carol comment $P3 "lol this is totally fine imo!!!" --paraphrase
else
  echo "Ollama not running on 127.0.0.1:11434 — skipped"
fi

step 15 the simple way: host, join, admit, propose, approve by number
H1=127.0.0.1:7080
H2=127.0.0.1:7081
mkdir -p "$D"/{erin,finn}
(cd "$D" && EHIKO_HOME="$D/.srv2" exec ehiko host --data "$D/host1" --listen $H1 --block-ms 300) > "$D/host1.log" 2>&1 &
HOST1=$!
wait_port $H1
INV1=$(grep -m1 -oE "ehiko join [^ ]+" "$D/host1.log" | awk '{print $3}')
echo "invite: $INV1"
echo "erin's notes" > "$D/erin/notes.txt"
as erin init --account erin
as erin
as erin join "$INV1"
(cd "$D" && EHIKO_HOME="$D/.finn" EHIKO_PASSWORD=pass-finn-123 ehiko join "$INV1" --account finn --no-wait) 2>&1
as erin
as erin admit finn
(cd "$D" && EHIKO_HOME="$D/.finn" EHIKO_PASSWORD=pass-finn-123 EHIKO_JOIN_WAIT=60 ehiko join "$INV1" finn) 2>&1
echo "more" >> "$D/finn/notes.txt"
as finn record "Finn adds more"
as finn propose
as erin review
as erin approve 1
as finn sync
as finn

step 16 team settings and votes
as erin settings
as erin settings who-decides everyone
as finn settings votes-needed 2
as erin votes

step 17 move hosting to finn while the old host is down
(cd "$D/finn" && EHIKO_HOME="$D/.finn" exec ehiko host --listen $H2 --block-ms 300) > "$D/host2.log" 2>&1 &
wait_port $H2
INV2=$(grep -m1 -oE "ehiko vote-host [^ ]+" "$D/host2.log" | awk '{print $3}')
echo "new host invite: $INV2"
kill $HOST1; sleep 1
as erin vote-host "$INV2"
as finn vote-host "$INV2"
sleep 2
as erin update
as erin settings | grep host
cat "$D/host2.log"

step 18 git import and export
G="$D/gitproj"; mkdir -p "$G"
git -C "$G" -c init.defaultBranch=main init -q
echo one > "$G/a.txt"; git -C "$G" add .; git -C "$G" -c user.name=Real -c user.email=r@x commit -qm "First git commit"
echo two >> "$G/a.txt"; git -C "$G" -c user.name=Real -c user.email=r@x commit -qam "Second git commit"
(cd "$G" && EHIKO_HOME="$D/.gina" ehiko init --account gina) 2>&1
(cd "$G" && EHIKO_HOME="$D/.gina" ehiko log) 2>&1
(cd "$G" && EHIKO_HOME="$D/.gina" ehiko export-git "$D/exported") 2>&1
git -C "$D/exported" log --format="%an | %s"

step 19 validators agree on blocks, with private delegation and host fallback
V1=127.0.0.1:7091
V2=127.0.0.1:7092
(cd "$D/erin" && EHIKO_HOME="$D/.erin" exec ehiko validate --listen $V1 --block-ms 300) > "$D/val-erin.log" 2>&1 &
wait_port $V1
(cd "$D/finn" && EHIKO_HOME="$D/.finn" exec ehiko validate --listen $V2 --block-ms 300) > "$D/val-finn.log" 2>&1 &
VALF=$!
wait_port $V2
sleep 1
as erin update
as finn update
as erin validators
as erin settings ordering validators
as finn settings ordering validators
as finn update
echo "agreed" > "$D/erin/agreed.txt"; as erin record "Agreed by validators"; as erin propose
as erin validators | grep "latest block"
as finn delegate erin
as erin validators
as finn delegate
as finn delegate me
kill $VALF; sleep 1
echo "fallback" > "$D/erin/fallback.txt"; as erin record "Sealed as a fallback"; as erin propose
as erin validators | grep "latest block"

step 20 the easy way: invite codes, save, ideas, overlapping changes
export EHIKO_LAN_PORT=17979 EHIKO_LAN_TARGETS=127.0.0.1:17979 EHIKO_LAN_BIND=127.0.0.1 EHIKO_HOST_BIND=127.0.0.1 EHIKO_HOST_PORT=7090 EHIKO_INVITE_KIB=1024
mkdir -p "$D/gina" "$D/hal"
echo "menu: soup" > "$D/gina/menu.txt"
as gina start . --preset small-team
CODE_OUT=$(cd "$D/gina" && EHIKO_HOME="$D/.gina" EHIKO_PASSWORD=pass-gina-123 EHIKO_ACCOUNT=gina ehiko invite 2>&1); echo "$CODE_OUT"
CODE=$(echo "$CODE_OUT" | grep -oE '[a-z]+-[a-z]+-[a-z]+-[0-9]{4}' | head -1)
(cd "$D/hal" && EHIKO_HOME="$D/.hal" EHIKO_PASSWORD=pass-hal-123 EHIKO_ACCOUNT=hal ehiko join "$CODE" --no-wait) 2>&1
as gina admit hal
as hal join "$CODE"
echo "menu: soup, bread" > "$D/hal/gina/menu.txt"
(cd "$D/hal/gina" && EHIKO_HOME="$D/.hal" EHIKO_PASSWORD=pass-hal-123 ehiko save "Add bread") 2>&1
as gina review
as gina approve 1
as gina idea dessert
echo "menu: cake" > "$D/gina/menu.txt"; as gina save "Cake instead"
as gina switch main
echo "menu: soup, salad" > "$D/gina/menu.txt"; as gina save "Add salad"
as gina combine dessert
as gina conflicts
as gina keep both
as gina save "Combine dessert"
as gina recrod
as gina ask "how do I take back a mistake"

step 21 access review, journal, browser UI
as gina access
as gina journal -n 8
as gina journal --verify
(cd "$D/gina" && EHIKO_HOME="$D/.gina" exec ehiko ui --no-open --port 7095 > "$D/ui.log" 2>&1) &
UIPID=$!
sleep 1; head -2 "$D/ui.log"
curl -s -o /dev/null -w "page: %{http_code}  " http://127.0.0.1:7095/ 2>/dev/null || echo "(curl not installed — open the link above in a browser)"
curl -s -o /dev/null -w "api without token: %{http_code}\n" http://127.0.0.1:7095/api/state 2>/dev/null
kill $UIPID 2>/dev/null; wait $UIPID 2>/dev/null

step 22 relay: reaching a host that nobody can connect to directly
RL=127.0.0.1:7096
ehiko relay --listen $RL > "$D/relay2.log" 2>&1 &
wait_port $RL
mkdir -p "$D/ivy" "$D/jo"
echo "plan" > "$D/ivy/plan.txt"
as ivy start .
as ivy config relay $RL
(cd "$D/ivy" && EHIKO_HOME="$D/.ivy" EHIKO_HOST_PORT=7097 ehiko host --background --public 10.255.255.1:9) 2>&1
sleep 2
CODE_OUT=$(cd "$D/ivy" && EHIKO_HOME="$D/.ivy" EHIKO_PASSWORD=pass-ivy-123 EHIKO_ACCOUNT=ivy EHIKO_HOST_PORT=7097 EHIKO_LAN=off ehiko invite 2>&1); echo "$CODE_OUT"
CODE=$(echo "$CODE_OUT" | grep -oE '[a-z]+-[a-z]+-[a-z]+-[0-9]{4}' | head -1)
(cd "$D/jo" && EHIKO_HOME="$D/.jo" EHIKO_PASSWORD=pass-jo-123 EHIKO_ACCOUNT=jo EHIKO_LAN=off EHIKO_CONNECT_SECS=1 ehiko join "$CODE" --relay $RL --no-wait) 2>&1
as ivy admit jo
(cd "$D/jo" && EHIKO_HOME="$D/.jo" EHIKO_PASSWORD=pass-jo-123 EHIKO_LAN=off EHIKO_CONNECT_SECS=1 ehiko join "$CODE") 2>&1
(cd "$D/jo/ivy" && EHIKO_HOME="$D/.jo" EHIKO_CONNECT_SECS=1 ehiko) 2>&1 | head -4

step 23 security extras: sbom, version, upgrade, stop background hosts
ehiko version
ehiko sbom | head -6
ehiko upgrade --check
as gina host --stop
as ivy host --stop
unset EHIKO_LAN_PORT EHIKO_LAN_TARGETS EHIKO_LAN_BIND EHIKO_HOST_BIND EHIKO_HOST_PORT

step 24 bench
ehiko bench
