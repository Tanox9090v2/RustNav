"""Publie une version sur les Releases GitHub.

  python tools/release.py --version 0.7.0 --notes "..." \
      --asset windows-x64=dist/RustNav-0.7.0-windows-x64.exe --asset linux-arm64=dist/RustNav-0.7.0-linux-arm64 \
      --file dist/RustNav-Setup-0.7.0-windows-universal.exe --file dist/RustNav-0.7.0-android.apk

Chaque binaire est signé (Ed25519) et décrit dans latest.json, que RustNav lit pour se
mettre à jour. Clé privée : variable RUSTNAV_SIGNING_KEY (chemin), jamais dans le dépôt.
Requiert la GitHub CLI (gh) connectée.
"""
import argparse, base64, datetime, hashlib, json, os, shutil, subprocess, sys, tempfile
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

REPO = 'Tanox9090v2/RustNav'
PLATFORMS = ('windows-x64', 'windows-x86', 'windows-arm64', 'linux-x64', 'linux-x86', 'linux-arm64', 'linux-armv7',
             'macos-arm64', 'macos-x64')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--version', required=True)
    ap.add_argument('--notes', default='')
    ap.add_argument('--asset', action='append', default=[], help='plateforme=chemin')
    ap.add_argument('--file', action='append', default=[])
    a = ap.parse_args()
    v = a.version
    path = os.environ.get('RUSTNAV_SIGNING_KEY') or os.path.join(os.path.expanduser('~'), '.rustnav-signing', 'update_ed25519.key')
    with open(path, 'rb') as f:
        key = Ed25519PrivateKey.from_private_bytes(f.read())
    stage = tempfile.mkdtemp(prefix='rustnav-release-')
    assets, files = {}, []
    for spec in a.asset:
        plat, _, src = spec.partition('=')
        if plat not in PLATFORMS or not os.path.isfile(src):
            sys.exit(f'asset invalide : {spec}')
        name = f'RustNav-{v}-{plat}' + ('.exe' if plat.startswith('windows') else '')
        files.append(shutil.copyfile(src, os.path.join(stage, name)))
        with open(src, 'rb') as f:
            digest = hashlib.sha256(f.read()).hexdigest()
        sig = base64.b64encode(key.sign(f'rustnav|{plat}|{v}|{digest}'.encode())).decode()
        assets[plat] = {'url': f'https://github.com/{REPO}/releases/download/v{v}/{name}',
                        'sha256': digest, 'size': os.path.getsize(src), 'sig': sig}
    names = {os.path.basename(p) for p in files}
    files += [shutil.copyfile(src, os.path.join(stage, os.path.basename(src))) for src in a.file
              if os.path.basename(src) not in names]
    manifest = os.path.join(stage, 'latest.json')
    with open(manifest, 'w', encoding='utf-8') as f:
        json.dump({'version': v, 'date': datetime.date.today().isoformat(), 'notes': a.notes, 'assets': assets}, f, ensure_ascii=False, indent=1)
    subprocess.run(['gh', 'release', 'create', f'v{v}', *files, manifest, '--repo', REPO,
                    '--title', f'RustNav {v}', '--notes', a.notes], check=True)
    shutil.rmtree(stage, ignore_errors=True)


if __name__ == '__main__':
    main()
