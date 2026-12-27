"""Verify a release archive, start the platform's player and exercise its actual HTTP origin."""
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import urlopen, Request
from zipfile import ZipFile

def main():
    target = sys.argv[1]
    if target == '--live':
        headers = {'User-Agent': 'Mozilla/5.0 (compatible; BluefinPlayerTest/1.0)'}
        with urlopen(Request('https://bluefin.mov/', headers=headers), timeout=20) as response:
            link = re.search(rb'href="(/assets/[0-9a-f]{24}/desktop.bin)"', response.read())[1].decode()
        with urlopen(Request('https://bluefin.mov'+link, headers=headers), timeout=60) as response:
            data = response.read(26*1024*1024)
    else:
        data = Path(target).read_bytes()
    if sha256(data).hexdigest() != os.environ['BLUEFIN_DESKTOP_SHA256']:
        raise RuntimeError('Unexpected player download')
    launcher = {'Darwin':'Bluefin-macOS','Windows':'Bluefin.exe','Linux':'Bluefin-linux'}[platform.system()]
    with tempfile.TemporaryDirectory() as tmp:
        with ZipFile(BytesIO(data)) as archive:
            assert archive.testzip() is None
            for name in [launcher,'Bluefin.player']:
                (Path(tmp)/name).write_bytes(archive.read('Bluefin/'+name))
        cmd = Path(tmp)/launcher
        cmd.chmod(0o755)
        proc = subprocess.Popen([str(cmd),'--no-open'],cwd=tmp)
        try:
            home = 'http://localhost:48327/'
            for _ in range(40):
                if proc.poll() is not None:
                    raise RuntimeError('The player stopped before opening')
                try:
                    with urlopen(home,timeout=3) as response:
                        assert response.headers.get('Content-Encoding') is None
                        assert "frame-ancestors 'none'" in response.headers['Content-Security-Policy']
                        html = response.read()
                    break
                except URLError:
                    time.sleep(.25)
            else:
                raise RuntimeError('Launcher unavailable')
            assert b'name="bluefin-player" content="portable"' in html
            for path, headers in [('/Bluefin.player',{}),('/../README.txt',{}),
                                  ('/',{'Host':'other.example.org'}),('/',{'Sec-Fetch-Site':'cross-site'})]:
                try:
                    urlopen(Request(home+path[1:],headers=headers), timeout=3)
                except HTTPError as err:
                    assert err.code == 404
                else:
                    raise AssertionError('Unexpected access to local files')
            subprocess.run(['node','tests/profile-browser.mjs','--portable',sys.argv[2]], check=True)
        finally:
            proc.terminate()
            proc.wait(timeout=10)

if __name__ == '__main__':
    main()
