"""Exercise the actual portable archive with local secret lookalikes."""
import hashlib
import importlib.util
from pathlib import Path
import tarfile
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('package_relay', Path(__file__).resolve().parents[1] / 'package_relay.py')
package_relay = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package_relay)


class RelayArchiveTests(unittest.TestCase):
    def test_templates_ship_but_operator_secrets_do_not(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'Cargo.toml').write_text('[package]\nversion = "1.0.1"\n')
            included = {'.env.example', '.env.managed.example', 'compose.managed.yaml',
                        'Caddyfile.managed', 'DEPLOY-MANAGED.md', 'dhrelay/__init__.py'}
            excluded = {'.env', '.env.managed', '.env.production', 'private.env',
                        'fullchain.pem', 'PRIVKEY.KEY', 'cert.crt', 'cert.p12', 'cert.pfx',
                        'tls/arbitrary-name', 'secrets/credentials', '__pycache__/cached.pyc'}
            for name in included | excluded:
                path = root / 'relay' / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name)
            output = package_relay.build_archive(root)
            first = output.read_bytes()
            with tarfile.open(output) as archive:
                self.assertEqual(set(archive.getnames()), {'relay/' + name for name in included})
                self.assertEqual(archive.extractfile('relay/.env.managed.example').read(), b'.env.managed.example')
            self.assertEqual(output.with_name(output.name + '.sha256').read_text(),
                             f'{hashlib.sha256(first).hexdigest()}  {output.name}\n')
            package_relay.build_archive(root)
            self.assertEqual(output.read_bytes(), first)
