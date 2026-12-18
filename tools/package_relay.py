#!/usr/bin/env python3
"""Build the standalone relay deployment archive without local secrets or caches."""
import gzip
import hashlib
import io
from pathlib import Path
import tarfile
import tomllib


def build_archive(root: Path) -> Path:
    version = tomllib.loads((root / 'Cargo.toml').read_text())['package']['version']
    output = root / 'target' / f'draimhorizons-relay-{version}.tar.gz'
    output.parent.mkdir(exist_ok=True)
    templates = {'.env.example', '.env.managed.example'}
    excluded_dirs = {'__pycache__', '.venv', '.git', 'tls', 'secrets'}
    excluded_suffixes = {'.pyc', '.log', '.pem', '.key', '.crt', '.p12', '.pfx', '.env'}
    files = [p for p in (root / 'relay').rglob('*') if p.is_file()
             and not p.is_symlink()
             and not any(part.lower() in excluded_dirs for part in p.relative_to(root).parts)
             and (not p.name.lower().startswith('.env') or p.name in templates)
             and p.suffix.lower() not in excluded_suffixes]
    with output.open('wb') as raw, gzip.GzipFile(filename='', mode='wb', fileobj=raw, mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode='w') as archive:
            for path in sorted(files):
                data = path.read_bytes()
                info = tarfile.TarInfo(path.relative_to(root).as_posix())
                info.size = len(data)
                info.mode = 0o644
                info.mtime = 0
                archive.addfile(info, io.BytesIO(data))
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    output.with_name(output.name + '.sha256').write_text(f'{digest}  {output.name}\n', encoding='utf-8')
    print(f'{output.name}: {len(files)} files, {output.stat().st_size} bytes, SHA256 {digest}')
    return output


if __name__ == '__main__':
    build_archive(Path(__file__).resolve().parents[1])
