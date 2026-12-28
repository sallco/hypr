"""Refresh only the current user's Kitty terminals, without enabling remote control."""
import os
import sys
from pathlib import Path

payload = Path(sys.argv[1]).read_bytes()
count = 0
for process in Path('/proc').glob('[0-9]*'):
    try:
        if process.stat().st_uid != os.getuid() or (process/'comm').read_text().strip() != 'kitty':
            continue
        for info in (process/'fdinfo').iterdir():
            try:
                index = next((line.split()[-1] for line in info.read_text().splitlines()
                              if line.startswith('tty-index:')), '')
                if not index.isdigit():
                    continue
                fd = os.open('/dev/pts/'+index, os.O_WRONLY|os.O_NONBLOCK|os.O_NOCTTY|os.O_NOFOLLOW)
                try:
                    if os.fstat(fd).st_uid == os.getuid() and os.write(fd,payload)==len(payload):
                        count += 1
                finally:
                    os.close(fd)
            except OSError:
                continue
    except OSError:
        continue
print('Kitty:', count)
