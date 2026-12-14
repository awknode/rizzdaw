"""Compare a standalone RustCrypto vector generator with the Python v2 fixtures."""
from pathlib import Path
import subprocess
import sys

from test_link_proof import DENIED, LIMIT, REPLY, REQUEST, line, proof_line, tag


def main(executable):
    key, client, server = (bytes(range(i, i + 32)) for i in (0, 32, 64))
    hello = line(b'H', client)
    proof = proof_line(key, client, server)

    def encode(body):
        return hello + line(b'C', tag(key, b'C', client, server, body), body)

    def response(body, reply):
        return proof + line(b'R', tag(key, b'R', client, server, body, reply), reply)

    def run(name, request, reply, expected=None):
        child = subprocess.run([executable], input=request + reply + b'\n',
                               capture_output=True, timeout=5)
        if (child.returncode, child.stdout, child.stderr) != (
                2 if expected is None else 0, expected or b'', b''):
            raise AssertionError(f'{name}: exit {child.returncode}, {len(child.stdout)} bytes')
        print(name, 'rejected' if expected is None else 'matched')

    for name, body, reply in [('receipt', REQUEST, REPLY), ('denial', REQUEST, DENIED),
                              ('utf8', '{"x":"é"}'.encode(), b'{"ok": true}')]:
        run(name, encode(body), reply, response(body, reply))
    full = REQUEST + b' ' * (LIMIT - len(encode(REQUEST)))
    large_reply = REPLY + b' ' * (LIMIT - len(response(full, REPLY)))
    run('both limits', encode(full), large_reply, response(full, large_reply))
    run('request +1', encode(full + b' '), REPLY)
    run('reply +1', encode(REQUEST), large_reply + b' ')
    good = encode(REQUEST)
    run('body altered', good[:-1] + b' \n', REPLY)
    run('wrong role', good.replace(b'V2 C ', b'V2 R '), REPLY)
    run('legacy version', good.replace(b'V2 H ', b'V1 H '), REPLY)
    run('trailing LF', good, REPLY + b'\n')
    run('invalid UTF-8', encode(b'\xff'), REPLY)
    run('nonce mismatch', line(b'H', server) + good[len(hello):], REPLY)
    run('reflected proof', hello + line(b'C', tag(key, b'S', client, server), REQUEST), REPLY)


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve(strict=True))
