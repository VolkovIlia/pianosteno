#!/usr/bin/env python3
"""PianoSteno reference proof, Python 3.10+, stdlib only.
Not a live MIDI driver or a pedagogically validated application.
"""
from __future__ import annotations
import argparse, hashlib, itertools, json, random, re, struct, sys
from dataclasses import dataclass
from pathlib import Path
from xml.etree.ElementTree import Element, SubElement, ElementTree, indent

ROOT = Path(__file__).resolve().parents[1]
HEX = '0123456789ABCDEF'
BPM = 72
# phase: bass, RH anchor, low/high pair, RH end, right-hand suggested finger map
PHASES = (
    ('I', 48, 60, (64,67), 64, {60:1,64:3,67:5}),
    ('IV',53, 69, (65,69), 65, {65:3,69:5}),
    ('V', 55, 62, (62,67), 59, {59:1,62:2,67:5}),
    ('I', 48, 60, (64,67), 60, {60:1,64:3,67:5}),
)
CHORD_PCS = ({0,4,7},{5,9,0},{7,11,2},{0,4,7})
LF = {48:5,53:2,55:1}
PUNCT = tuple('.,!?;:…—-«»()[]\n\t"')
CADENCE = frozenset('.!?…\n')
RU = 'абвгдеёжзийклмнопрстуфхцчшщъыьэюя'
BASE_CHARS = ''.join(dict.fromkeys(RU+RU.upper()+''.join(chr(i) for i in range(32,127))+'\n\r\t…—–«»„“”‘’№₽€£©®×÷±°\u00a0'))

@dataclass(frozen=True)
class Cell:
    phase: int
    digit: int
    right: tuple[int,...]
    left_attacks: tuple[int,...]
    bass: int
    def onsets(self):
        return tuple(sorted([(i,p) for i,p in enumerate(self.right)]+[(i,self.bass) for i in self.left_attacks]))

def cell(phase, digit):
    if not 0<=phase<4 or not 0<=digit<16: raise ValueError('cell range')
    _, bass, start, pair, end, _ = PHASES[phase]
    # Two RH pitch-choice bits, two LH articulation bits, one even parity bit.
    # Five observable binary choices => 16 valid of 32 potential patterns.
    pair2 = (60,67) if phase==0 else pair
    mid = (pair[(digit>>3)&1], pair2[(digit>>2)&1])
    mask=(digit&3)|((digit.bit_count()%2)<<2)
    return Cell(phase,digit,(start,*mid,end),(0,)+tuple(j for j in (1,2,3) if mask & (1<<(j-1))),bass)

def build_book():
    return tuple(tuple(cell(p,d) for d in range(16)) for p in range(4))
BOOK = build_book()
LOOKUP = tuple({c.onsets():c.digit for c in row} for row in BOOK)

def valid_scalar(ch):
    return len(ch)==1 and not 0xD800<=ord(ch)<=0xDFFF

def frequencies(path):
    rows=[]; seen=set()
    for line in Path(path).read_text(encoding='utf-8').splitlines():
        fields=line.split()
        if len(fields)!=2: continue
        w,n=fields
        if not re.fullmatch('[а-яё]+(?:-[а-яё]+)*',w) or w in seen: continue
        try: n=int(n)
        except ValueError: continue
        if n<=0: continue
        seen.add(w); rows.append((w,n))
    return sorted(rows,key=lambda x:(-x[1],x[0]))

def dictionary(rows):
    # The sample uses rank; production uses weighted optimization and held-out text.
    words=[w for w,n in rows]
    d={'0':' '}
    for i,w in enumerate(words[:7],1):d[HEX[i]]=w
    short=[a+b for a in '89AB' for b in HEX]
    seq=list(PUNCT)+[w for w in words[7:]]
    for k,v in zip(short,seq): d[k]=v
    used=set(d.values())
    long=[a+b+c for a in 'CD' for b in HEX for c in HEX]
    seq=[w for w in words if w not in used]+[' '+w for w in words]
    for k,v in zip(long,dict.fromkeys(seq)):d[k]=v
    for i,ch in enumerate(BASE_CHARS):d[f'E{i:02X}']=ch
    assert len(BASE_CHARS)<=256
    return d

class Codec:
    def __init__(self, d):
        self.d=dict(d)
        self.byfirst={}
        self.check_dictionary()
        for k,v in sorted(self.d.items()):self.byfirst.setdefault(v[0],[]).append((v,k))
    def check_dictionary(self):
        for k,v in self.d.items():
            if not k or any(c not in HEX for c in k) or k[0]=='F' or len(k)!=self.length(k[0]):raise ValueError('bad code '+k)
            if not v or any(not valid_scalar(ch) for ch in v):raise ValueError('invalid literal')
            if any(ch in CADENCE for ch in v) and v not in CADENCE:raise ValueError('cadence only as single literal')
    @staticmethod
    def length(first):
        return 1 if first in '01234567' else 2 if first in '89AB' else 3 if first in 'CDE' else None
    @staticmethod
    def close(phase):return (-phase)%4
    def encode(self, text):
        """Shortest path on positions x four phases. Exact spacing and case."""
        if any(not valid_scalar(ch) for ch in text):raise ValueError('invalid Unicode scalar')
        n=len(text); costs=[[0]*4 for _ in range(n+1)]; best=[[None]*4 for _ in range(n+1)]
        for p in range(4):costs[n][p]=2+self.close((p+2)%4)
        for i in range(n-1,-1,-1):
            ch=text[i]
            options=[(v,k) for v,k in self.byfirst.get(ch,()) if text.startswith(v,i)]
            options.append((ch,'F1'+f'{ord(ch):06X}'))
            for p in range(4):
                cs=[]
                for v,k in options:
                    q=(p+len(k))%4; pad=self.close(q) if v in CADENCE else 0
                    q=(q+pad)%4
                    cs.append((len(k)+pad+costs[i+len(v)][q],k,v,pad,q))
                c,k,v,pad,q=min(cs);costs[i][p]=c;best[i][p]=(k,v,pad,q)
        i=p=0; out=[]
        while i<n:
            k,v,pad,q=best[i][p];out.append(k+'0'*pad);i+=len(v);p=q
        out.append('F0'+'0'*self.close((p+2)%4))
        return ''.join(out)
    def decode(self, digits):
        if any(c not in HEX for c in digits):raise ValueError('nonhex digit')
        i=0; out=[]
        def take(n):
            nonlocal i
            if i+n>len(digits):raise ValueError('truncated token')
            s=digits[i:i+n];i+=n;return s
        def close():
            if take(self.close(i%4)).strip('0'):raise ValueError('invalid cadence bridge')
        while i<len(digits):
            start=i;first=take(1)
            if first=='F':
                op=take(1)
                if op=='0':
                    close()
                    if i!=len(digits):raise ValueError('trailing data')
                    return ''.join(out)
                if op!='1':raise ValueError('reserved opcode')
                num=int(take(6),16)
                if num>0x10FFFF or 0xD800<=num<=0xDFFF:raise ValueError('invalid scalar')
                v=chr(num)
            else:
                take(self.length(first)-1);k=digits[start:i]
                if k not in self.d:raise ValueError('unassigned outline '+k)
                v=self.d[k]
            out.append(v)
            if v in CADENCE:close()
        raise ValueError('missing END')

def cells(digits):return [BOOK[i%4][int(d,16)] for i,d in enumerate(digits)]

def check_step(a,b):
    l,r=a; L,R=b
    assert l<r and L<R
    assert abs(R-r)<=8 and abs(L-l)<=7
    # Conservative two-voice profile: prohibit similar motion into a perfect octave/fifth.
    assert not ((L-l)*(R-r)>0 and (R-L)%12 in (0,7))
    # All B's are dominant leading tones in this profile; resolve upward to C.
    if r%12==11: assert R-r==1

def verify_music():
    inside=edges=0
    for p,row in enumerate(BOOK):
        assert len(LOOKUP[p])==16
        for c in row:
            assert len(c.right)==4 and c.left_attacks[0]==0
            assert {x%12 for x in (*c.right,c.bass)}<=CHORD_PCS[p]
            assert 21<=c.bass<min(c.right)<=max(c.right)<=108
            assert max(c.right)-min(c.right)<=9
            assert c.bass in LF and all(x in PHASES[p][5] for x in c.right)
            for a,b in zip(c.right,c.right[1:]):check_step((c.bass,a),(c.bass,b));inside+=1
            for q in BOOK[(p+1)%4]:
                check_step((c.bass,c.right[-1]),(q.bass,q.right[0]));edges+=1
    return {'cells':64,'unique_per_phase':16,'internal_steps':inside,'adjacent_cell_pairs':edges,
            'capacity_bits_per_cell':4,'capacity_bits_per_beat':2,'beats_per_cell':2,
            'qualification':'symbolic C-major two-voice profile only; no anatomical or aesthetic validation'}

def grid_onsets(cs,bpm=BPM, jitter_ms=0, seed=7):
    rng=random.Random(seed); slot_ms=30000/bpm
    events=[]
    for i,c in enumerate(cs):
        for slot,p in c.onsets():
            events.append({'t_ms':(4*i+slot)*slot_ms+rng.uniform(-jitter_ms,jitter_ms),'note':p,'velocity':72})
    return sorted(events,key=lambda e:e['t_ms'])

def decode_onsets(events,count,bpm=BPM, origin_ms=0.0, window_ms=45.0):
    """Reference clocked decoder. Real input must add onset tracking and lifecycle.
    Events are note-ons only; absolute origin and cell count supplied by score/session.
    """
    if bpm<=0 or not 0<window_ms<15000/bpm:raise ValueError('clock window')
    step=30000/bpm; buckets=[[] for _ in range(count)]
    for e in events:
        if not 1<=e['velocity']<=127:raise ValueError('not positive note-on')
        q=(e['t_ms']-origin_ms)/step;k=round(q)
        if abs(q-k)*step>window_ms or not 0<=k<count*4:raise ValueError('event outside grid')
        buckets[k//4].append((k%4,e['note']))
    out=[]
    for i,b in enumerate(buckets):
        key=tuple(sorted(b))
        if key not in LOOKUP[i%4]:raise ValueError(f'unknown cell {i}')
        out.append(HEX[LOOKUP[i%4][key]])
    return ''.join(out)

def vlq(n):
    a=[n&127];n>>=7
    while n:a.append((n&127)|128);n>>=7
    return bytes(reversed(a))

def export_midi(cs,path,bpm=BPM):
    events=[(0,0,b'\xff\x51\x03'+int(60_000_000/bpm).to_bytes(3,'big')),(0,0,b'\xff\x58\x04\x02\x02\x18\x08'),(0,0,b'\xc0\x00')]
    slot=240
    def note(p,t,dur,vel):
        events.extend([(t,2,bytes([0x90,p,vel])),(t+dur,1,bytes([0x80,p,0]))])
    for i,c in enumerate(cs):
        t=i*4*slot
        for j,p in enumerate(c.right):note(p,t+j*slot,slot*85//100,76 if j==0 else 68)
        for a,b in zip(c.left_attacks,(*c.left_attacks[1:],4)):note(c.bass,t+a*slot,(b-a)*slot-15,55 if a else 61)
    track=bytearray();last=0
    for t,order,data in sorted(events):track+=vlq(t-last)+data;last=t
    end=len(cs)*4*slot;track+=vlq(end-last)+b'\xff\x2f\x00'
    Path(path).write_bytes(b'MThd'+struct.pack('>IHHH',6,0,1,480)+b'MTrk'+struct.pack('>I',len(track))+track)

def export_musicxml(cs,path,bpm=BPM):
    score=Element('score-partwise',version='4.0');partlist=SubElement(score,'part-list');sp=SubElement(partlist,'score-part',id='P1');SubElement(sp,'part-name').text='Piano';part=SubElement(score,'part',id='P1')
    def add(parent,tag,value=None,**kw):
        e=SubElement(parent,tag,**kw);e.text=None if value is None else str(value);return e
    def note(m,p,dur,staff,fing):
        n=add(m,'note');pi=add(n,'pitch');add(pi,'step',{0:'C',2:'D',4:'E',5:'F',7:'G',9:'A',11:'B'}[p%12]);add(pi,'octave',p//12-1);add(n,'duration',dur);add(n,'voice',staff);add(n,'type',{1:'eighth',2:'quarter',3:'quarter',4:'half'}[dur]);
        if dur==3:add(n,'dot')
        add(n,'staff',staff);add(add(add(n,'notations'),'technical'),'fingering',fing)
    for i,c in enumerate(cs):
        m=add(part,'measure',number=str(i+1))
        if i==0:
            a=add(m,'attributes');add(a,'divisions',2);add(add(a,'key'),'fifths',0);tm=add(a,'time');add(tm,'beats',2);add(tm,'beat-type',4);add(a,'staves',2)
            for staff,sign,line in [(1,'G',2),(2,'F',4)]:cl=add(a,'clef',number=str(staff));add(cl,'sign',sign);add(cl,'line',line)
            direction=add(m,'direction',placement='above');met=add(add(direction,'direction-type'),'metronome');add(met,'beat-unit','quarter');add(met,'per-minute',bpm);add(direction,'sound',tempo=str(bpm))
        for p in c.right:note(m,p,1,1,PHASES[c.phase][5][p])
        add(add(m,'backup'),'duration',4)
        for a,b in zip(c.left_attacks,(*c.left_attacks[1:],4)):note(m,c.bass,b-a,2,LF[c.bass])
    indent(score);ElementTree(score).write(path,encoding='utf-8',xml_declaration=True)

def selftest(codec, rows):
    result=verify_music();rng=random.Random(20261129)
    texts=['','я не знаю.','Я пишу музыку.','Привет, мир! Как дела?','Ёж — ёлка; «плот» ≠ «плод».\n  123,45 ₽\t@a+b=c #️⃣ 🎹','e\u0301 é \r\n\u00a0','\0\x01\U0010FFFF']
    samples=[''.join(chr(rng.choice([rng.randrange(32,127),rng.randrange(0x400,0x500),rng.randrange(0x1F300,0x1FA00)])) for _ in range(rng.randrange(1,51))) for _ in range(250)]
    for t in texts+samples:
        d=codec.encode(t);assert len(d)%4==0 and codec.decode(d)==t
        assert codec.decode(decode_onsets(grid_onsets(cells(d),jitter_ms=30),len(d)))==t
    # All possible literal Unicode scalars represented by F1 followed by valid end, including cadence padding.
    # Exhaustive scalar arithmetic/format test (does not synthesize millions of musical cells).
    scalar_count=0
    for cp in range(0x110000):
        if 0xD800<=cp<=0xDFFF:continue
        assert codec.decode(f'F1{cp:06X}F000')==chr(cp);scalar_count+=1
    # Exhaustive single note-on edits on the four-slot grid. Pitch substitutions stay in a slot.
    rejected_del=rejected_add=rejected_sub=undetected_shift=0
    for p,row in enumerate(BOOK):
        for c in row:
            ev=list(c.onsets());assert tuple(ev) in LOOKUP[p]
            for i,(slot,pitch) in enumerate(ev):
                rem=ev[:i]+ev[i+1:]
                assert tuple(sorted(rem)) not in LOOKUP[p];rejected_del+=1
                for replacement in range(21,109):
                    if replacement==pitch:continue
                    assert tuple(sorted(rem+[(slot,replacement)])) not in LOOKUP[p];rejected_sub+=1
                for slot2 in range(4):
                    if slot2==slot:continue
                    if tuple(sorted(rem+[(slot2,pitch)])) in LOOKUP[p]:undetected_shift+=1
            for slot in range(4):
                for pitch in range(21,109):
                    assert tuple(sorted(ev+[(slot,pitch)])) not in LOOKUP[p];rejected_add+=1
    malformed=['','F','F0','F0FFFF','F2','F1FFFFFFF000','F100D800F000','Z','F1']
    for v in malformed:
        try:codec.decode(v)
        except ValueError:pass
        else:raise AssertionError(v)
    # Weighted payload only: no END/cadence overhead. Compare letter-only to dictionary, training sample.
    def payload(w,full):
        # encode with exact segmentation, no end or punctuation (word forms only)
        a=[0]+[10**9]*len(w)
        for i in range(len(w)):
            for v,k in full.byfirst.get(w[i],()):
                if w.startswith(v,i):a[i+len(v)]=min(a[i+len(v)],a[i]+len(k))
            a[i+1]=min(a[i+1],a[i]+8)
        return a[-1]
    literal=Codec({k:v for k,v in codec.d.items() if k[0]=='E' or k=='0'})
    total=sum(n for _,n in rows);base=sum(n*payload(w,literal) for w,n in rows)/total
    opt=sum(n*payload(w,codec) for w,n in rows)/total
    result.update({'roundtrip_text_cases':len(texts)+len(samples),'jitter_roundtrip_cases':len(texts)+len(samples),'jitter_ms':30,'scalar_values_checked':scalar_count,'malformed_stream_cases':len(malformed),'rejected_single_note_deletions':rejected_del,'rejected_single_note_insertions':rejected_add,'rejected_same_slot_pitch_substitutions':rejected_sub,'known_undetected_slot_shifts':undetected_shift,'frequency_sample_rows':len(rows),'dictionary_entries':len(codec.d),'weighted_literal_cells_per_word':round(base,4),'weighted_dictionary_cells_per_word':round(opt,4),'weighted_payload_reduction_pct':round(100*(1-opt/base),2),'sample_only_no_heldout':True})
    return result

def main():
    ap=argparse.ArgumentParser();ap.add_argument('--freq',type=Path,default=ROOT/'fixtures/frequency_sample.tsv');ap.add_argument('--text',default='я не знаю.');ap.add_argument('--text-file',type=Path);ap.add_argument('--out',type=Path,default=ROOT/'artifacts');ap.add_argument('--test',action='store_true');args=ap.parse_args()
    rows=frequencies(args.freq);d=dictionary(rows);co=Codec(d);args.out.mkdir(parents=True,exist_ok=True)
    text=args.text_file.read_bytes().decode('utf8') if args.text_file else args.text
    stream=co.encode(text);cs=cells(stream);assert co.decode(decode_onsets(grid_onsets(cs),len(cs)))==text
    (args.out/'dictionary.json').write_text(json.dumps(d,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    (args.out/'codebook.json').write_text(json.dumps([[{'phase':c.phase,'digit':HEX[c.digit],'rh':c.right,'lh_bass':c.bass,'lh_attacks':c.left_attacks,'rh_fingers':[PHASES[c.phase][5][x] for x in c.right],'lh_finger':LF[c.bass]} for c in row] for row in BOOK],indent=2)+'\n',encoding='utf8')
    (args.out/'demo.json').write_text(json.dumps({'text':text,'digits':stream,'bpm':BPM,'cells':len(cs),'duration_s':len(cs)*120/BPM,'onsets':grid_onsets(cs)},ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    export_midi(cs,args.out/'demo.mid');export_musicxml(cs,args.out/'demo.musicxml')
    if args.test:
        report=selftest(co,rows);(args.out/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print(json.dumps(report,ensure_ascii=False,indent=2))
    print('text:',repr(text),'digits:',stream,'cells:',len(cs),'seconds:',round(len(cs)*120/BPM,2))
if __name__=='__main__':main()
