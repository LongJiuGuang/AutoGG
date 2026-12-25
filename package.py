"""Build the Windows release and verify the archive contents with Python 3.11+."""
import os
import shutil
import subprocess
import tomllib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


def main():
    root = Path(__file__).resolve().parent
    os.chdir(root)
    subprocess.run([str(root / 'cargo.cmd'), 'build', '--release', '--locked'], check=True)
    version = tomllib.loads(Path('Cargo.toml').read_text('utf-8'))['package']['version']
    dist = Path('dist')
    dist.mkdir(exist_ok=True)
    binary = dist / 'AutoGG.exe'
    shutil.copy2('target/release/AutoGG.exe', binary)
    archive = dist / f'AutoGG-{version}-win-x64.zip'

    docs = [Path(s) for s in ['README.md', 'CONTRIBUTORS.md', 'CONTRIBUTING.md',
                              'THIRD-PARTY-NOTICES.txt']]
    sources = [Path(s) for s in ['.gitignore', '.gitattributes', 'Cargo.toml', 'Cargo.lock', 'cargo.cmd',
                                 'build.rs', 'app.rc', 'AutoGG.ico', 'package.py', 'src/panel.xaml']]
    for folder in ['src', 'tests', 'examples']:
        sources.extend(sorted(Path(folder).glob('*.rs')))
    files = {p.name: p for p in [binary, *docs]}
    files.update({f'source/{p.as_posix()}': p for p in [*sources, *docs]})
    with ZipFile(archive, 'w', ZIP_DEFLATED, compresslevel=9) as bundle:
        for name, path in files.items():
            bundle.write(path, name)
    with ZipFile(archive, 'r') as bundle:
        if bundle.namelist() != list(files):
            raise ValueError('Archive contents mismatch')
        for name, path in files.items():
            if bundle.read(name) != path.read_bytes():
                raise ValueError(f'Archive mismatch at {name}')
    print(f'Verified {len(files)} files in {archive}.')


if __name__ == '__main__':
    main()
