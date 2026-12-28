#!/usr/bin/env python3
"""Pair a new device and optionally share one library from this headless host."""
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
    libraries = call("listLibraries")["libraries"]
    if not libraries:
        raise ValueError("No shareable libraries. Check the media account and folder permissions.")
    invitation = call("issue", lifetimeSeconds=300)
    if not invitation.get("code"):
        raise ValueError("No invitation available. Check Connect on the server.")
    print("Open Bluefin on the device you want to connect.")
    print("Open Connect, enter this private invitation and choose Connect.")
    print(invitation["code"], flush=True)
    print("Pairing alone shares nothing. Remote access requires separate approval.")
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        added = endpoints(call("status")) - endpoints(before)
        if len(added) > 1:
            raise ValueError("More than one device linked. No library shared.")
        if added:
            peer, = added
            print("Check the newly linked device before continuing.")
            for number, folder in enumerate(libraries, 1):
                print(number, json.dumps(folder["name"], ensure_ascii=True), folder["collectionType"])
            choice = input("Choose one library number or press Return to leave the device connected only. ").strip()
            if not choice:
                return False
            if choice not in {str(i) for i in range(1, len(libraries) + 1)}:
                raise ValueError("Invalid choice. No library shared.")
            folder = libraries[int(choice) - 1]
            folder_id = str(uuid.UUID(folder["folderId"]))
            label = json.dumps(folder["name"], ensure_ascii=True)
            if input(f"Share {label} with this device? Type SHARE to confirm. ") != "SHARE":
                return False
            if endpoints(call("status")) - endpoints(before) != {peer}:
                raise ValueError("The linked device changed. No library shared.")
            call("grantLibrary", endpoint=list(peer), folderId=folder_id)
            return True
        time.sleep(2)
    raise ValueError("Pairing timed out. No library shared.")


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
        count = len(call("listLibraries")["libraries"])
        print(f"{count} libraries available for sharing.")
    else:
        print("Library approval saved." if link(call) else "Device paired. No library shared.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, EOFError, KeyboardInterrupt) as error:
        sys.exit(str(error) if type(error) is ValueError else "Unable to finish linking. Check the local Connect service.")
