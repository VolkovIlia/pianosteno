#!/usr/bin/env python3
"""Independent file-structure checks for generated artifacts.
Stdlib checks always run; optional mido independently parses SMF.
"""
import json, struct, sys
from pathlib import Path
from xml.etree import ElementTree as ET
import pianosteno as p
import robust_profile as r

ROOT=p.ROOT; OUT=ROOT/'artifacts'

def check_smf_header(path):
    b=path.read_bytes(); assert b[:4]==b'MThd'
    size,fmt,tracks,ppq=struct.unpack('>IHHH',b[4:14]);assert (size,fmt,tracks,ppq)==(6,0,1,480)
    assert b[14:18]==b'MTrk' and struct.unpack('>I',b[18:22])[0]==len(b)-22
    assert b.endswith(b'\xff\x2f\x00')

def check_xml(path):
    root=ET.parse(path).getroot();assert root.tag=='score-partwise';n=0
    for measure in root.findall('./part/measure'):
        totals={1:0,2:0}
        for note in measure.findall('note'):
            staff=int(note.findtext('staff'));totals[staff]+=int(note.findtext('duration'))
            assert 1<=int(note.findtext('./notations/technical/fingering'))<=5
        assert totals=={1:4,2:4} and measure.findtext('backup/duration')=='4'
        n+=1
    return n

def main():
    files=sorted(OUT.glob('*.mid'));assert len(files)==5
    for path in files:check_smf_header(path)
    n=check_xml(OUT/'demo.musicxml');d=json.loads((OUT/'demo.json').read_text());assert n==d['cells']
    result={'smf_header_checks':len(files),'musicxml_measures_checked':n,'independent_mido':'NOT_RUN (optional dependency not installed)'}
    try:import mido
    except ImportError:pass
    else:
        counts={}
        co=p.Codec(json.loads((OUT/'dictionary.json').read_text()))
        for f in files:
            m=mido.MidiFile(f);assert m.ticks_per_beat==480
            tick=0;events=[];keys=set()
            for e in m.tracks[0]:
                tick+=e.time
                if e.type=='note_on' and e.velocity:
                    assert e.note not in keys;keys.add(e.note);events.append({'t_ms':tick*60000/(p.BPM*480),'note':e.note,'velocity':e.velocity})
                elif e.type=='note_off' or (e.type=='note_on' and not e.velocity):
                    assert e.note in keys;keys.remove(e.note)
            assert not keys
            if f.name=='demo.mid':assert co.decode(p.decode_onsets(events,d['cells']))==d['text']
            elif f.name=='robust_demo.mid':
                d2=json.loads((OUT/'robust_demo.json').read_text());assert co.decode(r.decode(events,d2['cells']))==d2['text']
            else:
                item=json.loads((OUT/'academic_templates.json').read_text())[f.stem.removeprefix('template_')]
                expected=sorted((x['slot']*240,x['pitch']) for x in item['notes'])
                actual=sorted((round(x['t_ms']*p.BPM*480/60000),x['note']) for x in events);assert actual==expected
            counts[f.name]=len(events)
        result['independent_mido']='PASS';result['note_on_counts']=counts
    (OUT/'file_verification.json').write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result,indent=2))
if __name__=='__main__':main()
