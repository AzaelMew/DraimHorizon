#!/usr/bin/env python3
"""Build the deployment image and check its health as its non-root runtime user."""
from pathlib import Path
import os
import json
import tempfile
from datetime import datetime, timedelta, timezone
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]


def validate_managed(docker, env):
    """Validate isolated Compose/TLS config without publishing host ports."""
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import NameOID

    with tempfile.TemporaryDirectory() as directory:
        tls = Path(directory)
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, 'relay-horizon.draimcido.net')])
        now = datetime.now(timezone.utc)
        certificate = (x509.CertificateBuilder().subject_name(name).issuer_name(name)
                       .public_key(key.public_key()).serial_number(x509.random_serial_number())
                       .not_valid_before(now - timedelta(minutes=1))
                       .not_valid_after(now + timedelta(days=1))
                       .add_extension(x509.SubjectAlternativeName([
                           x509.DNSName('relay-horizon.draimcido.net')]), critical=False)
                       .sign(key, hashes.SHA256()))
        (tls / 'fullchain.pem').write_bytes(certificate.public_bytes(serialization.Encoding.PEM))
        private = tls / 'privkey.pem'
        private.write_bytes(key.private_bytes(serialization.Encoding.PEM,
                            serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        private.chmod(0o600)
        managed_env = dict(env, DOMAIN='relay-horizon.draimcido.net',
                           RELAY_IMAGE='claim-borders-relay:verify', RELAY_TLS_DIR=str(tls),
                           RELAY_PRIVATE_SUBNET='172.29.51.0/24', RELAY_PROXY_IP='172.29.51.2',
                           RELAY_SERVICE_IP='172.29.51.3', RELAY_ACCESS_TOKEN='must-not-propagate',
                           RELAY_DEEPL_API_KEY='must-not-propagate')
        compose = docker + ['compose', '-f', str(ROOT / 'relay' / 'compose.managed.yaml'),
                            '-p', f'claim-relay-managed-test-{os.getpid()}']
        config = json.loads(subprocess.check_output(compose + ['config', '--format', 'json'], env=managed_env))
        relay, caddy = config['services']['relay'], config['services']['caddy']
        assert not relay.get('ports'), 'relay must not expose a host port'
        assert relay['environment']['RELAY_ACCESS_TOKEN'] == ''
        assert relay['environment']['RELAY_DEEPL_API_KEY'] == ''
        assert relay['environment']['RELAY_TRUSTED_PROXY_CIDRS'] == '172.29.51.2/32'
        assert len(caddy['ports']) == 1
        assert caddy['ports'][0]['target'] == 443 and str(caddy['ports'][0]['published']) == '9443'
        mount = next(v for v in caddy['volumes'] if v['target'] == '/run/relay-tls')
        assert mount['read_only'] and not mount['bind']['create_host_path']
        # Match the protected certificate's owner; production uses root-owned TLS files.
        try:
            subprocess.run(compose + ['run', '--rm', '--no-deps', '--user', f'{os.getuid()}:{os.getgid()}', 'caddy', 'validate',
                           '--config', '/etc/caddy/Caddyfile', '--adapter', 'caddyfile'],
                           env=managed_env, check=True)
            print('PASS: managed Compose isolation, empty shared credentials and Caddy TLS loading')
        finally:
            subprocess.run(compose + ['down', '--volumes'], env=managed_env, check=False,
                           stdout=subprocess.DEVNULL)


def main():
    env = os.environ.copy()
    for key in ('DOCKER_HOST', 'DOCKER_CONTEXT', 'DOCKER_TLS', 'DOCKER_TLS_VERIFY', 'DOCKER_CERT_PATH'):
        env.pop(key, None)
    docker = ['docker', '--host=unix:///var/run/docker.sock']
    build = docker + ['build', '-q', '-t', 'claim-borders-relay:verify']
    if env.get('CODEX_PROXY_CERT'):
        build += ['--secret', 'id=proxy_ca,src=/etc/ssl/certs/ca-certificates.crt']
    subprocess.run(build + [str(ROOT / 'relay')], env=env, check=True, stdout=subprocess.DEVNULL)
    validate_managed(docker, env)
    name = 'claim-relay-container-test'
    subprocess.run(docker + ['run', '-d', '--name', name, 'claim-borders-relay:verify'], env=env, check=True, stdout=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 10
        while True:
            code = "import urllib.request; assert urllib.request.build_opener(urllib.request.ProxyHandler({})).open('http://127.0.0.1:8765/healthz',timeout=1).status==200"
            result = subprocess.run(docker + ['exec', name, 'python', '-c', code], env=env, capture_output=True)
            if result.returncode == 0:
                print('PASS: deployment container health, non-root user and readable source')
                break
            if time.monotonic() > deadline:
                subprocess.run(docker + ['logs', '--tail', '10', name], env=env)
                raise RuntimeError('relay container failed its health check')
            time.sleep(.1)
    finally:
        subprocess.run(docker + ['rm', '-f', name], env=env, stdout=subprocess.DEVNULL, check=False)
        subprocess.run(docker + ['image', 'rm', 'claim-borders-relay:verify'], env=env, stdout=subprocess.DEVNULL, check=False)

if __name__ == '__main__':
    main()
