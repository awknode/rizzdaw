"""Check a single private delivery log, optionally hashing local bytes. No network."""
import argparse
import hashlib
import json
from pathlib import Path
import re

STAGES = ("BUILD_COMPLETE", "ARTIFACT_HASHED", "TRANSFER_INITIATED",
          "AVAILABLE_TO_RECEIVER", "RECEIVER_HASH_VERIFIED", "VERIFICATION_CLAIMED",
          "VERIFICATION_COMPLETE")
IDENTITY = ("product", "profile", "platform", "revision", "tree", "name", "bytes", "sha256")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def text(obj, key):
    value = obj.get(key)
    require(isinstance(value, str) and value.strip(), f"missing {key}")
    return value.strip()


def check(record, local=None):
    sender, receiver, owner, _ = [text(record, k) for k in ("sender", "receiver", "delivery_owner", "mechanism")]
    require(sender.casefold() != receiver.casefold(), "independent receiver required")
    artifact = record["artifact"]
    for k in IDENTITY:
        if k != "bytes":
            text(artifact, k)
    require(type(artifact['bytes']) is int and artifact['bytes'] > 0, "invalid byte length")
    for k, length in (("revision", 40), ("tree", 40), ("sha256", 64)):
        require(re.fullmatch(r"[0-9a-f]{%d}" % length, artifact[k]), f"invalid {k}")
    events = record["events"]
    require(isinstance(events, list) and 1 <= len(events) <= 8, "invalid event count")
    for i, event in enumerate(events):
        stage = text(event, "stage")
        require(stage == STAGES[i] if i < 7 else stage in ("ACCEPTED", "REJECTED"), "stage out of order")
        actor = text(event, "actor")
        require(actor in ((sender,) if i < 2 else (sender, owner) if i == 2 else (receiver,)), "wrong witness")
        text(event, "evidence")
        require(event['sha256'] == artifact['sha256'], "artifact changed")
        if i == 4:
            require(event['observed_bytes'] == artifact['bytes'] and type(event['observed_bytes']) is int
                    and event['observed_sha256'] == artifact['sha256'], "receiver digest/size mismatch")
        if i >= 5:
            require(text(event, 'scope') == text(events[5], 'scope'), 'verification scope changed')
    if local:
        require(local.name == artifact['name'] and local.stat().st_size == artifact['bytes'], 'wrong local file')
        digest = hashlib.sha256()
        with local.open('rb') as src:
            for chunk in iter(lambda: src.read(1 << 20), b''):
                digest.update(chunk)
        require(digest.hexdigest() == artifact['sha256'], 'wrong local digest')
    return dict(stage=stage, independently_delivered=len(events) >= 5,
                verdict=stage if len(events) == 8 else None, local_match=True if local else None)


def check_acceptance(record, sender_log, scope, mechanism, local):
    """Bind the verdict to the original transfer and independently declared matrix."""
    require(local is not None, 'local artifact required')
    require(check(sender_log)['stage'] == 'TRANSFER_INITIATED', 'expected frozen sender log')
    for key in ('sender', 'delivery_owner', 'receiver', 'artifact'):
        require(record[key] == sender_log[key], f'changed {key}')
    require(record['events'][:3] == sender_log['events'], 'changed sender events')
    # The successful private route may supersede an inaccessible relay.
    require(text(record, 'mechanism') == mechanism, 'unexpected delivery mechanism')
    result = check(record, local)
    require(result['verdict'] == 'ACCEPTED', 'accepted verdict required')
    require(text(record['events'][5], 'scope') == scope, 'unexpected verification scope')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('record', type=Path)
    parser.add_argument('--local', type=Path)
    parser.add_argument('--sender-log', type=Path)
    parser.add_argument('--expected-scope')
    parser.add_argument('--expected-mechanism')
    args = parser.parse_args()
    try:
        record = json.loads(args.record.read_bytes())
        pins = (args.sender_log, args.expected_scope, args.expected_mechanism)
        if any(pin is not None for pin in pins):
            require(all(pins), 'provide --sender-log, --expected-scope and --expected-mechanism together')
            result = check_acceptance(record, json.loads(args.sender_log.read_bytes()),
                                      args.expected_scope, args.expected_mechanism, args.local)
        else:
            result = check(record, args.local)
        print(json.dumps(result))
    except (ValueError, KeyError, AttributeError, TypeError, OSError) as error:
        parser.error(str(error))
