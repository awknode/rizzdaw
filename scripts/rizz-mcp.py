"""Local RizzDAW MCP stdio server (Python 3.10+). See docs/mcp.md."""
import argparse
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

PROTOCOL = '2025-06-18'
MAX_LINE = 1 << 20
TIMEOUT = 30
RESERVED = re.compile(r'CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[0-9¹²³]', re.I)


def encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(',', ':'))


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError('Duplicate JSON field')
    return obj


def failure(code, message):
    return {'ok': False, 'error': {'code': code, 'message': message}}


def plain_name(name):
    return (isinstance(name, str) and name.isprintable() and len(name) <= 255
            and name.lower().endswith(('.rizz', '.rizz.json')) and name[0] not in ' .-'
            and '..' not in name and not re.search(r'[<>:"/\\|?*]', name)
            and not RESERVED.fullmatch(name.partition('.')[0].rstrip()))


def regular(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return False
    return (stat.S_ISREG(info.st_mode) and info.st_nlink == 1
            and not getattr(info, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def tools(write):
    song = {'type': 'string', 'description': 'Plain filename ending in .rizz or .rizz.json'}
    recipe = {
        'type': 'object', 'required': ['version', 'revision', 'actions'],
        'additionalProperties': False,
        'properties': {
            'version': {'type': 'integer', 'const': 1},
            'revision': {'type': 'string', 'description': 'Source revision from rizz_inspect'},
            'actions': {'type': 'array', 'items': {'type': 'object'},
                        'description': 'Ordered edits from rizz_actions'},
        },
    }

    def tool(name, description, **fields):
        return {'name': name, 'description': description,
                'inputSchema': {'type': 'object', 'properties': fields,
                                'required': list(fields), 'additionalProperties': False},
                'annotations': {'readOnlyHint': name != 'rizz_apply', 'openWorldHint': False,
                                'destructiveHint': False}}

    catalog = [
        tool('rizz_actions', 'Discover supported recipe actions, limits and examples.'),
        tool('rizz_songs', 'List project filenames in the configured folder.'),
        tool('rizz_inspect', 'Read tracks, clips, IDs and source revision.', song=song),
        tool('rizz_plan', 'Preview all edits without saving.', song=song, recipe=recipe),
    ]
    if write:
        catalog.append(tool('rizz_apply', 'Save approved edits to a new sibling project.',
                            song=song, recipe=recipe, output=song))
    return {item['name']: item for item in catalog}


def execute(config, name, args):
    folder = config.folder
    if name == 'rizz_songs':
        songs = sorted(p.name for p in folder.iterdir() if plain_name(p.name) and regular(p))
        return {'ok': True, 'songs': songs}

    command = [config.cli, name.removeprefix('rizz_')]
    data = b''
    if 'song' in args:
        song = args['song']
        if not plain_name(song) or not regular(folder / song):
            return failure('invalid_song', 'Choose a regular project from rizz_songs.')
        command.append(folder / song)
    if 'recipe' in args:
        recipe = args['recipe']
        revision = recipe.get('revision') if isinstance(recipe, dict) else None
        if not isinstance(revision, str) or not revision:
            return failure('invalid_recipe', 'Supply recipe.revision from rizz_inspect.')
        data = encode(recipe).encode('utf-8')
        command.append('-')
    if 'output' in args:
        output = args['output']
        if not plain_name(output):
            return failure('invalid_output', 'Supply a plain .rizz or .rizz.json filename.')
        # Includes dangling links. The CLI also publishes atomically without replacement.
        if os.path.lexists(folder / output):
            return failure('output_exists', 'Choose an unused project name.')
        command.append(folder / output)

    proc = subprocess.run(command, input=data, capture_output=True, timeout=TIMEOUT)
    result = json.loads((proc.stderr if proc.returncode else proc.stdout).decode('utf-8'))
    if not isinstance(result, dict) or result.get('ok') is not (proc.returncode == 0):
        raise ValueError('unexpected CLI response')
    if 'output' in result:
        result['output'] = args.get('output')
    return result


def call(config, name, args):
    try:
        result = execute(config, name, args)
    except subprocess.TimeoutExpired:
        result = failure('timeout', 'CLI timed out. Check rizz_songs before retrying a write.')
    except OSError:
        result = failure('io', 'Check the configured CLI and folder permissions.')
    except (ValueError, RecursionError):
        result = failure('cli_error', 'Expected a JSON response from a compatible RizzDAW CLI.')
    return {'isError': not result['ok'], 'structuredContent': result,
            'content': [{'type': 'text', 'text': encode(result)}]}


def error(code, message, request_id=None):
    return {'jsonrpc': '2.0', 'id': request_id, 'error': {'code': code, 'message': message}}


class Server:
    def __init__(self, config):
        self.config = config
        self.catalog = tools(config.allow_write)
        self.phase = 'new'

    def handle(self, request):
        if (not isinstance(request, dict) or request.get('jsonrpc') != '2.0'
                or not isinstance(request.get('method'), str)):
            return error(-32600, 'Invalid request')
        method = request['method']
        params = request.get('params', {})
        if 'id' not in request:
            if method == 'notifications/initialized' and self.phase == 'starting':
                self.phase = 'ready'
            return None  # Never run tools from notifications.
        key = request['id']
        if type(key) not in (str, int):
            return error(-32600, 'Invalid request id')
        if not isinstance(params, dict):
            return error(-32602, 'Expected object params', key)

        if method == 'ping':
            result = {}
        elif method == 'initialize' and self.phase == 'new':
            if not isinstance(params.get('protocolVersion'), str):
                return error(-32602, 'Missing protocolVersion', key)
            self.phase = 'starting'
            result = {'protocolVersion': PROTOCOL, 'capabilities': {'tools': {}},
                      'serverInfo': {'name': 'rizzdaw', 'version': '1.0.0'}}
        elif self.phase != 'ready':
            return error(-32002, 'Complete MCP initialization first', key)
        elif method == 'tools/list':
            result = {'tools': list(self.catalog.values())}
        elif method == 'tools/call':
            name = params.get('name')
            args = params.get('arguments', {})
            if not isinstance(name, str) or name not in self.catalog:
                return error(-32602, 'Unknown or disabled tool', key)
            fields = self.catalog[name]['inputSchema']['properties']
            if not isinstance(args, dict) or args.keys() != fields.keys():
                return error(-32602, 'Check required and unexpected tool arguments', key)
            result = call(self.config, name, args)
        else:
            return error(-32601, 'Method not found', key)
        return {'jsonrpc': '2.0', 'id': key, 'result': result}


def serve(server):
    stream = sys.stdin.buffer
    while line := stream.readline(MAX_LINE + 1):
        if len(line) > MAX_LINE:
            while line and not line.endswith(b'\n'):
                line = stream.readline(MAX_LINE + 1)
            reply = error(-32600, 'Request exceeds 1 MiB')
        else:
            try:
                message = json.loads(line.decode('utf-8'), object_pairs_hook=unique_object)
                encode(message).encode('utf-8')  # Reject non-finite numbers and lone surrogates.
                reply = server.handle(message)
            except (ValueError, RecursionError):
                reply = error(-32700, 'Invalid JSON')
        if reply is not None:
            sys.stdout.buffer.write(json.dumps(reply, separators=(',', ':')).encode('ascii') + b'\n')
            sys.stdout.buffer.flush()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--cli', type=Path, required=True)
    parser.add_argument('--folder', type=Path, required=True)
    parser.add_argument('--allow-write', action='store_true', help='Enable new project copies')
    options = parser.parse_args()
    for path in (options.cli, options.folder):
        if not path.is_absolute() or str(path).startswith(('//', '\\\\')) or path.is_symlink():
            parser.error('Use absolute local paths without links.')
    if not options.folder.is_dir() or not options.cli.is_file() or not os.access(options.cli, os.X_OK):
        parser.error('Expected an existing folder and executable CLI.')
    if os.name == 'nt' and options.cli.suffix.lower() != '.exe':
        parser.error('Expected a CLI executable (.exe).')
    serve(Server(options))
