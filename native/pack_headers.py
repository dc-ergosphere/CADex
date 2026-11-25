"""Rebuild the pinned OCCT interface archive from the unpacked cadrum SDK.

Usage: python native/pack_headers.py PATH_TO_OCCT_8_0_1_REV4_SDK
This is a maintainer tool. Cargo builds and CADex use the checked-in archive.
"""
from io import BytesIO
from pathlib import Path
import hashlib
import lzma
import re
import sys
import tarfile

native = Path(__file__).resolve().parent
sdk = Path(sys.argv[1]).resolve()
inc = sdk / "inc"
inputs = [*native.glob("*.cpp"), *native.glob("*.hxx")]
files = {}
includes = re.compile(rb'^\s*#\s*(?:include\s*|define\s+\w+\s+)[<"]([^>"]+)[>"]', re.MULTILINE)
while inputs:
    for name in includes.findall(inputs.pop().read_bytes()):
        name = name.decode("ascii")
        header = inc / name
        if header.is_file() and "inc/" + name not in files:
            files["inc/" + name] = header
            inputs.append(header)
for name in ("LICENSE_LGPL_21.txt", "OCCT_LGPL_EXCEPTION.txt"):
    files[name] = sdk / name
payload = BytesIO()
with tarfile.open(fileobj=payload, mode="w", format=tarfile.USTAR_FORMAT) as archive:
    for name, path in sorted(files.items()):
        data = path.read_bytes()
        info = tarfile.TarInfo(name)
        info.size = len(data)
        info.mode = 0o644
        archive.addfile(info, BytesIO(data))
archive_bytes = lzma.compress(payload.getvalue(), format=lzma.FORMAT_XZ,
                              check=lzma.CHECK_CRC64, preset=6)
(native / "occt-8.0.1-headers.tar.xz").write_bytes(archive_bytes)
print(len(files) - 2, "headers,", len(archive_bytes), "bytes,",
      hashlib.sha256(archive_bytes).hexdigest())
