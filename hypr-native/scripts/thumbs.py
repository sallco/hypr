import sys, os, tempfile, fcntl
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageOps

# Keep enough detail for the enlarged tile and high-DPI outputs.
thumbnail_size = (720, 928)
source, cache = map(Path, sys.argv[1:])
cache.mkdir(parents=True, exist_ok=True)
lock = (cache / '.lock').open('w')
try:
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.exit()

def render(path):
    dest = cache / (str(path.relative_to(source)) + '.jpg')
    try:
        stamp = path.stat().st_mtime_ns
        if dest.exists() and dest.stat().st_mtime_ns == stamp:
            try:
                with Image.open(dest) as cached:
                    if cached.size == thumbnail_size:
                        return
            except OSError:
                pass
        dest.parent.mkdir(parents=True, exist_ok=True)
        with Image.open(path) as im:
            im.draft('RGB', thumbnail_size)
            thumb = ImageOps.fit(ImageOps.exif_transpose(im), thumbnail_size, Image.Resampling.LANCZOS)
            with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False) as tmp:
                thumb.convert('RGB').save(tmp, 'JPEG', quality=92, subsampling=0)
            os.utime(tmp.name, ns=(stamp, stamp))
            os.replace(tmp.name, dest)
    except (OSError, ValueError, Image.DecompressionBombError) as err:
        print(path, err, file=sys.stderr)

with ThreadPoolExecutor(2) as pool:
    list(pool.map(render, (p for p in source.rglob('*') if p.suffix.lower() in {'.png','.jpg','.jpeg','.webp'} and p.is_file())))
