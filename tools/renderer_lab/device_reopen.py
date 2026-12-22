"""G7 data-only inspection oracle. No file resolution, evaluation or VM imports."""

from dataclasses import dataclass
import hashlib
import json
import math
import re
import uuid

MAX_BYTES = 4 << 20
MAX_ITEMS = 65536
LABEL = r'[A-Za-z0-9._-]{1,128}'
CAPABILITIES = {'parameter', 'parameterBatch', 'event', 'route'}


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def encode(data):
    return json.dumps(data, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()


def require(test, status='invalid'):
    if not test:
        raise ValueError(status)


def parse(raw):
    """Reject ambiguous input before selecting any package or approval identity."""
    require(type(raw) is bytes and 0 < len(raw) <= MAX_BYTES)

    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs))
        for key in obj:
            key.encode('utf-8')
        return obj

    try:
        data = json.loads(raw.decode('utf-8'), object_pairs_hook=unique)
    except (ValueError, RecursionError):
        raise ValueError('invalid') from None
    require(type(data) is dict)
    pending = [(data, 0)]
    count = 0
    while pending:
        item, level = pending.pop()
        count += 1
        require(level <= 24 and count <= MAX_ITEMS)
        if isinstance(item, (dict, list)):
            children = item.values() if isinstance(item, dict) else item
            require(len(children) <= MAX_ITEMS - count - len(pending))
            pending.extend((v, level + 1) for v in children)
        elif type(item) is float:
            require(math.isfinite(item))
        elif type(item) is str:
            item.encode('utf-8')
    return data


def label(value):
    return isinstance(value, str) and re.fullmatch(LABEL, value) is not None


def digest(value):
    return isinstance(value, str) and re.fullmatch('[a-f0-9]{64}', value) is not None


def package(raw, pin):
    require(sha(raw) == pin, 'content-changed')
    obj = parse(raw)
    require(
        set(obj) - {'presentation'}
        == {'format', 'schemaVersion', 'packageId', 'packageVersion', 'control', 'state'}
    )
    require(
        obj['format'] == 'manifold.package'
        and type(obj['schemaVersion']) is int
        and obj['schemaVersion'] == 1,
        'incompatible',
    )
    require(label(obj['packageId']) and label(obj['packageVersion']))
    ctrl = obj['control']
    require(type(ctrl) is dict and set(ctrl) == {'language', 'format', 'bundle', 'sha256'})
    require(ctrl['language'] == 'javascript' and ctrl['format'] == 'iife', 'incompatible')
    require(isinstance(ctrl['bundle'], str) and ctrl['bundle'] and isinstance(ctrl['sha256'], str))
    require(sha(ctrl['bundle'].encode()) == ctrl['sha256'].lower(), 'bundle-mismatch')
    state = obj['state']
    require(
        type(state) is dict
        and state.get('format') == 'manifold.project'
        and type(state.get('schemaVersion')) is int
        and state['schemaVersion'] == 1
        and state.get('projectId') == 'manifold.graph-workspace'
        and type(state.get('signal')) is dict
        and {'inputs', 'outputs', 'nodes', 'connections', 'initialParameters'} <= set(state['signal']),
        'incompatible',
    )
    return obj


@dataclass(frozen=True)
class LocalReview:
    # These facts come exclusively from the host, never from the document.
    engine: str
    catalog: str
    installed: frozenset[str] = frozenset()
    approved: frozenset[str] = frozenset()
    revoked: frozenset[str] = frozenset()


@dataclass(frozen=True)
class Inspection:
    original: bytes
    status: str
    review_key: str | None = None

    def save_copy(self):
        return self.original

    def may_prepare(self):
        return self.status == 'review-matched'


def inspect(raw, packages, local):
    """Inspect one lab instance. Even a match still needs native validation and admission."""
    require(type(raw) is bytes)
    try:
        ref = parse(raw)
        require(ref['schema'] == 'rizz-device-inspection/v1', 'incompatible')
        require(isinstance(ref['instance'], str) and str(uuid.UUID(ref['instance'])) == ref['instance'])
        pin = ref['package_sha256']
        deps = ref['dependencies']
        caps = ref['capabilities']
        require(digest(pin) and label(ref['publisher']) and label(ref['packageId']) and label(ref['version']))
        require(type(deps) is list and len(deps) <= 64 and all(map(digest, deps)))
        require(len(deps) == len(set(deps)) and pin not in deps)
        require(
            type(caps) is list and len(caps) == len(set(caps)) and set(caps) <= CAPABILITIES,
            'unsupported-scope',
        )
        require(digest(local.engine) and digest(local.catalog))
        require(ref['engine'] == local.engine and ref['catalog'] == local.catalog, 'incompatible')
        require(not local.revoked.intersection([pin, *deps]), 'revoked')
        if ref['storage'] == 'embedded':
            require(type(ref['embedded']) is str)
            wire = ref['embedded'].encode()
        else:
            require(ref['storage'] == 'referenced' and 'embedded' not in ref)
            require(pin in packages, 'missing-package')
            wire = packages[pin]
        require(type(wire) is bytes and len(wire) <= MAX_BYTES)
        obj = package(wire, pin)
        require(
            obj['packageId'] == ref['packageId'] and obj['packageVersion'] == ref['version'],
            'identity-changed',
        )
        require(set(deps) <= local.installed, 'missing-dependency')
        # Only the explicitly enumerated fields participate in execution policy.
        # Extensions, project-supplied approval bits and locators stay opaque.
        identity = {
            k: ref[k]
            for k in (
                'schema',
                'instance',
                'publisher',
                'packageId',
                'version',
                'package_sha256',
                'engine',
                'catalog',
            )
        }
        identity.update(capabilities=sorted(caps), dependencies=sorted(deps))
        key = sha(encode(identity))
        status = (
            'revoked'
            if key in local.revoked
            else 'review-matched'
            if key in local.approved
            else 'review-required'
        )
        return Inspection(raw, status, key)
    except (KeyError, ValueError, TypeError, AttributeError) as exc:
        status = str(exc) if type(exc) is ValueError else 'invalid'
        if status not in {
            'incompatible',
            'content-changed',
            'unsupported-scope',
            'revoked',
            'missing-package',
            'missing-dependency',
            'identity-changed',
            'bundle-mismatch',
        }:
            status = 'invalid'
        return Inspection(raw, status)
