"""Local synchronized lyrics. No network requests or playback polling."""
import json
import hashlib
import tempfile
import re
from bisect import bisect_right
from pathlib import Path

folder = Path.home()/'.local/share/hypr-native/lyrics'
stamp = re.compile(r'\[(\d+):(\d{1,2}(?:[.:]\d+)?)\]')

def linked_file(artist,title):
    name = json.dumps([artist.casefold().strip(),title.casefold().strip()])
    return folder/'linked'/(hashlib.sha256(name.encode()).hexdigest()+'.lrc')

def link_track(artist,title,source):
    src = Path(source)
    if not src.is_file() or src.stat().st_size>512000:
        raise ValueError
    text = src.read_text(encoding='utf-8-sig')
    if not title or not parse(text.splitlines()):
        raise ValueError
    dest = linked_file(artist,title)
    dest.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.NamedTemporaryFile(mode='w',dir=dest.parent,delete=False) as out:
        out.write(text)
    Path(out.name).replace(dest)

def read_track(artist, title):
    key = f'{artist} - {title}'
    if not title:
        return []
    offset = 0
    direct = linked_file(artist,title)
    if not direct.is_file() and len(key.encode()) <= 250:
        direct = folder/(key.replace('/','_')+'.lrc')
    try:
        if not direct.is_file():
            entries = json.loads((folder/'lyrics_map.json').read_text())
            entry = next((v for k,v in entries.items() if k.casefold()==key.casefold()),{})
            backend = entry.get('backend')
            code = str(entry.get('id',''))
            if backend not in ('LRCLIB','NetEase') or not code.isdigit():
                return []
            direct = folder/backend/(code+'.lrc')
            offset = int(entry.get('offset',0))
        if direct.stat().st_size>512000:
            return []
        lines = direct.read_text(encoding='utf-8-sig',errors='replace').splitlines()
    except (OSError,ValueError,TypeError):
        return []
    return parse(lines,offset)

def parse(lines,offset=0):
    result = []
    for line in lines:
        text = stamp.sub('',line).strip()
        for minutes,seconds in stamp.findall(line):
            ms = int((int(minutes)*60+float(seconds.replace(':','.')))*1000)
            result.append((ms-offset,text))
    return sorted(result,key=lambda item:item[0])

def frame(lines,ms):
    i=bisect_right(lines,ms,key=lambda pair:pair[0])-1
    return tuple(lines[j][1] if 0<=j<len(lines) else '' for j in range(i-2,i+3))
