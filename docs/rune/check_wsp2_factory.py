"""Check factory project references in an existing Studio source or extracted tree.

Adapted from PR9 f50ac1288 and 2297d29c5. Run with the directory containing
catalog.json. This inventory check does not run the renderer or modify assets.
"""
import argparse
import json
from pathlib import Path, PureWindowsPath


def asset(root, folder, relative):
    if not isinstance(relative, str) or not relative or PureWindowsPath(relative).anchor:
        raise ValueError(f'invalid relative path: {relative!r}')
    path = folder
    for part in relative.replace('\\', '/').split('/'):
        if part in ('', '.'):
            continue
        if part == '..':
            if path == root:
                raise ValueError(f'outside factory: {relative!r}')
            path = path.parent
        else:
            if ':' in part:
                raise ValueError(f'invalid component: {part!r}')
            path /= part
            if path.is_symlink() or getattr(path, 'is_junction', lambda: False)():
                raise ValueError(f'redirected asset: {path}')
    if not path.is_file() or not path.stat().st_size or not path.resolve().is_relative_to(root):
        raise ValueError(f'missing or unsafe asset: {path}')
    return path


def verify(root):
    root = root.resolve(strict=True)
    entries = json.loads(asset(root, root, 'catalog.json').read_bytes())
    if not isinstance(entries, list):
        raise ValueError('expected a catalog list')
    projects = refs = 0
    for entry in entries:
        if not isinstance(entry, dict) or not entry.get('category'):
            raise ValueError('invalid catalog entry')
        if entry['category'] not in ('Templates', 'Songs'):
            continue
        file = asset(root, root, entry.get('path'))
        data = json.loads(file.read_bytes())
        project = data.get('project') if isinstance(data, dict) else None
        if not isinstance(project, dict) or not project:
            raise ValueError(f'{file}: invalid project')
        media = project.get('media', [])
        if not isinstance(media, list):
            raise ValueError(f'{file}: expected a media list')
        for i, item in enumerate(media):
            try:
                asset(root, file.parent, item.get('rel_path') if isinstance(item, dict) else None)
            except ValueError as error:
                raise ValueError(f'{file}: media {i}: {error}') from error
            refs += 1
        projects += 1
    if not projects or not refs:
        raise ValueError('empty project or media inventory')
    return projects, refs


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('factory', type=Path)
    projects, refs = verify(parser.parse_args().factory)
    print(f'{projects} projects, {refs} backing references')
