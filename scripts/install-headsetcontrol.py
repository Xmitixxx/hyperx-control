#!/usr/bin/env python3
"""Install pinned upstream helper, verifying its GitHub release SHA-256."""
import hashlib, io, pathlib, platform, shutil, subprocess, sys, tarfile, tempfile, urllib.request, zipfile
prefix = pathlib.Path(sys.argv[1])
version = '4.3.0'
base = 'https://github.com/Sapd/HeadsetControl/releases/download/' + version + '/'
def fetch(name, checksum):
    data = urllib.request.urlopen(base + name, timeout=60).read()
    if hashlib.sha256(data).hexdigest() != checksum:
        raise RuntimeError('SHA-256 mismatch for ' + name)
    return data
source = fetch('headsetcontrol-4.3.0.tar.gz', '918dcacf8aef347744b36b2d259d76880fa64b3869f0f8ef26b6576b873d28a7')
doc = prefix / 'share/doc/hyperx-control/headsetcontrol'
doc.mkdir(parents=True, exist_ok=True)
(doc / 'headsetcontrol-4.3.0-source.tar.gz').write_bytes(source)
with tempfile.TemporaryDirectory(prefix='hyperx-headsetcontrol-') as tmp:
    tmp = pathlib.Path(tmp)
    # Prefer the distro's working helper, otherwise validate upstream's binary.
    candidates = [pathlib.Path(p) for p in [shutil.which('headsetcontrol')] if p]
    if platform.machine() == 'x86_64':
        data = fetch('headsetcontrol-linux-x86_64.zip', 'a2f8b8655fa9893b4fbbe0c9c5d10c22b85d2c16ab84352afec097adceabc2d9')
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            binary = tmp / 'headsetcontrol'
            binary.write_bytes(archive.read('headsetcontrol'))
            binary.chmod(0o755)
            candidates.append(binary)
    selected = None
    for binary in candidates:
        if subprocess.run([str(binary), '--version'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
            selected = binary
            break
    if selected is None:
        # Native compilation also supports ARM64 and older C++ runtime versions.
        with tarfile.open(fileobj=io.BytesIO(source)) as archive:
            archive.extractall(tmp / 'source', filter='data')
        cmake = next((tmp / 'source').rglob('CMakeLists.txt')).parent
        build = tmp / 'build'
        subprocess.run(['cmake', '-S', str(cmake), '-B', str(build), '-DCMAKE_BUILD_TYPE=Release', '-DBUILD_TESTING=OFF'], check=True)
        subprocess.run(['cmake', '--build', str(build), '-j2'], check=True)
        selected = next(p for p in build.rglob('headsetcontrol') if p.is_file())
    target = prefix / 'libexec/hyperx-control/headsetcontrol'
    target.parent.mkdir(parents=True, exist_ok=True)
    if selected.resolve() != target.resolve():
        shutil.copy2(selected, target)
    target.chmod(0o755)
    subprocess.run([str(target), '--version'], check=True)
    with tarfile.open(fileobj=io.BytesIO(source)) as archive:
        for member in archive:
            if pathlib.PurePosixPath(member.name).name in ('LICENSE', 'COPYING') and member.isfile():
                (doc / 'LICENSE').write_bytes(archive.extractfile(member).read())
    rules = subprocess.check_output([str(target), '-u'])
    (doc / '70-headsetcontrol.rules').write_bytes(rules)
print('HeadsetControl installed. Source and license saved in', doc)
