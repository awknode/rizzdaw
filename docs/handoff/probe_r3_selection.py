"""Reproduce R3 welcome fallback selection in isolation, without building Rune.

Run inside the quick slot with the R3 Git objects available. The extracted
scanner is pinned; entries are names, not projects. This measures candidate
selection only; Windows QA verifies actual restoration and teardown.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

R3 = '344b566b6339cfd0cbb62a1b6538f52cf0aca3e4'
PROBE = 'bd8689972ab714f78687666ce528335faa1fd732'
PATH = 'experimental/rune/src/studio/welcome.rs'
BLOB = '1558d37b50d8acf915c9bb73f72c301ca36f8c6c'


def scanner():
    for pin in (R3, PROBE):
        oid = subprocess.check_output(['git', 'rev-parse', f'{pin}:{PATH}'], text=True).strip()
        if oid != BLOB:
            raise ValueError('unreviewed source blob')
    text = subprocess.check_output(['git', 'cat-file', 'blob', BLOB]).decode()
    start = text.index('    pub fn scan_recovery(')
    end = text.index('\n}', start)
    if '.recovery.first()' not in text or 'candidate().or(scanned)' not in text:
        raise ValueError('unexpected fallback')
    return text[start:end]


PREFIX = '''use std::path::PathBuf;
struct Entry { path: PathBuf }
struct Recents { entries: Vec<Entry> }
#[derive(Default)]
struct State { scanned: bool, recovery: Vec<PathBuf> }
impl State {
'''
SUFFIX = '''
}
fn main() {
    let entries = std::env::args_os().skip(1).map(|path| Entry { path: path.into() }).collect();
    let mut state = State::default();
    state.scan_recovery(&Recents { entries });
    for path in state.recovery { println!("{}", path.display()); }
}
'''


def main():
    parent = Path(os.environ['CARGO_TARGET_DIR']).resolve(strict=True)
    source = PREFIX + scanner() + SUFFIX
    with tempfile.TemporaryDirectory(dir=parent) as folder:
        root = Path(folder)
        program = root / 'scanner'
        subprocess.run(['rustc', '--edition=2024', '-', '-o', program], input=source,
                       check=True, text=True, env={**os.environ, 'TMPDIR': folder})
        results = []

        def observe(case, entries, wanted):
            stdout = subprocess.check_output([program, *entries], text=True)
            paths = [Path(line) for line in stdout.splitlines()]
            selected = paths[0] if paths else None
            def relative(path):
                return str(path.relative_to(root)) if path else None
            results.append(dict(case=case, count=len(paths), selected=relative(selected),
                                expected=relative(wanted), match=selected == wanted))

        def project(name):
            directory = root / name
            directory.mkdir()
            path = directory / 'Song.rizz'
            path.touch()
            os.utime(path, (100, 100))
            return path

        def checkpoint(path, time):
            key = '12345678-1234-4234-8234-123456789abc'
            unique = f'87654321-4321-4321-8321-{time:012d}'
            file = path.with_name(f'{path.name}.rune_{key}_{time * 10**9}_{unique}.rizz')
            file.touch()
            os.utime(file, (time, time))
            return file

        source_path = project('same')
        observe('empty', [source_path], None)
        old = checkpoint(source_path, 200)
        observe('one', [source_path], old)
        latest = checkpoint(source_path, 400)
        observe('two-generations', [source_path], latest)
        other = project('other')
        newer = checkpoint(other, 500)
        observe('recent-order-a', [source_path, other], newer)
        observe('recent-order-b', [other, source_path], newer)
        for case in ('directory', 'malformed', 'stale', 'unrelated'):
            path = project(case)
            if case == 'directory':
                path.with_name('Song.rizz.rune_dir.rizz').mkdir()
            if case == 'malformed':
                path.with_name('Song.rizz.rune_.rizz').touch()
            if case == 'stale':
                checkpoint(path, 50)
            if case == 'unrelated':
                checkpoint(path.with_name('Other.rizz'), 200)
            observe(case, [path], None)
        print(json.dumps(dict(blob=BLOB, harness=hashlib.sha256(source.encode()).hexdigest(),
                              results=results), indent=2))


if __name__ == '__main__':
    main()
