#!/usr/bin/env python3
"""Link a headless library to a passkey using its private local control socket."""
import argparse
import json
import os
import socket
import stat
import sys
import time
import uuid


def control(path, action, **fields):
    entry = os.stat(path, follow_symlinks=False)
    if not stat.S_ISSOCK(entry.st_mode) or entry.st_uid != os.getuid() or entry.st_mode & 0o077:
        raise ValueError("Use the private Connect socket as the service owner.")
    with socket.socket(socket.AF_UNIX) as client:
        client.settimeout(20)
        client.connect(path)
        client.sendall(json.dumps(dict(action=action, **fields)).encode())
        client.shutdown(socket.SHUT_WR)
        with client.makefile("rb") as reader:
            result = json.loads(reader.read(1_048_576))
    if action == "pendingApprovals" and isinstance(result, list):
        return result
    if not isinstance(result, dict) or result.get("error") or action == "pendingApprovals":
        raise ValueError("Bluefin refused the operation. Check the local account and current link.")
    return result


def endpoints(snapshot):
    return {tuple(p["endpoint_id"]) for p in snapshot["peers"]}


def link(call):
    before = call("status")
    if before.get("issuing") or before.get("pendingPhase"):
        raise ValueError("Finish the existing Connect invitation first.")
    if any(row["owner"] for row in call("accountLinks")["profiles"]):
        raise ValueError("The account is already linked.")
    invitation = call("issue", lifetimeSeconds=300)
    if not invitation.get("code"):
        raise ValueError("No invitation available. Check Connect on the server.")
    print("Unlock Bluefin with your passkey on a phone or computer.")
    print("Open Connect, enter this private invitation and choose Connect.")
    print(invitation["code"], flush=True)
    print("Open the shared library, then open Connect settings to verify your passkey.")
    print("Only continue if you just paired your own browser.")
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        added = endpoints(call("status")) - endpoints(before)
        if len(added) > 1:
            raise ValueError("More than one device linked. No account assigned.")
        if added:
            profiles = [p for p in call("accountLinks")["profiles"] if tuple(p["endpoint"]) in added]
            if len(profiles) == 1:
                profile = profiles[0]
                if profile["owner"]:
                    return
                label = profile["account"]
                answer = input(f"Share your watch history and preferences with the new browser ({label})? Type LINK to confirm. ")
                if answer != "LINK":
                    raise ValueError("Account unchanged. Remove the device in Connect to withdraw library access.")
                if call("linkAccount", account=label).get("linked"):
                    return
                raise ValueError("The account link was not confirmed.")
        time.sleep(2)
    raise ValueError("Verification timed out. No account assigned. Check linked devices in Connect.")


def review(call):
    pending = call("pendingApprovals")
    if not pending:
        print("No pending requests.")
        return
    ids = set()
    for entry in pending:
        request_id = str(uuid.UUID(entry["id"]))
        if request_id in ids or request_id != entry["id"]:
            raise ValueError("Invalid pending request.")
        ids.add(request_id)
        # Terminal escape sequences and bidi controls must never reach the display.
        print(json.dumps(entry, ensure_ascii=True, indent=2))
    print("Match the action, account, details and full ID on your device.")
    response = input("Type approve <id> or deny <id>. Press Return to cancel. ").split()
    if not response:
        return
    if len(response) != 2 or response[0] not in ("approve", "deny") or response[1] not in ids:
        raise ValueError("Use an exact ID from the list. Nothing changed.")
    decision, request_id = response
    reply = call(decision + "Request", id=request_id)
    if reply.get("id") != request_id or reply.get("approved") is not (decision == "approve"):
        raise ValueError("The decision could not be confirmed. Check pending requests again.")
    print("Approved. Retry the same action on your device." if decision == "approve" else "Request declined.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--socket", default=os.environ.get("BLUEFIN_LOCAL_CONNECT_SOCKET"))
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--review", action="store_true", help="review a pending request on the trusted host")
    modes.add_argument("--check", action="store_true", help="check configuration without issuing a code")
    args = parser.parse_args()
    if not args.socket:
        parser.error("Set BLUEFIN_LOCAL_CONNECT_SOCKET or use --socket")
    if not args.check and not (sys.stdin.isatty() and sys.stdout.isatty()):
        parser.error("Use an interactive terminal to keep invitations out of logs.")
    def call(action, **fields):
        return control(args.socket, action, **fields)
    if args.review:
        review(call)
    elif args.check:
        call("status")
        call("accountLinks")
        print("Account linking is available.")
    else:
        link(call)
        print("Account linked. Reopen your library in Bluefin.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, EOFError, KeyboardInterrupt) as error:
        sys.exit(str(error) if type(error) is ValueError else "Unable to finish linking. Check the local Connect service.")
