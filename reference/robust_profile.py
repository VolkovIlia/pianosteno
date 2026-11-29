#!/usr/bin/env python3
"""R3: Hamming(7,4) carrier in 3/4; all single grid-onset edits detected.
Reference P2 remains the faster 2/4 comparison. This is a clocked simulator.
"""
import itertools,json,random,struct
from pathlib import Path
from pianosteno import ROOT,PHASES,CHORD_PCS,LF,HEX,BPM,Cell,Codec,dictionary,frequencies,check_step,vlq
SLOTS=6

def hamming(d):
    a,b,c,e=((d>>j)&1 for j in (3,2,1,0))
    return (a,b,c,e,a^b^e,a^c^e,b^c^e)

def cell(p,d):
    _,bass,start,pair,end,_=PHASES[p]
    bits=hamming(d);alt=(60,67) if p==0 else pair
    choices=(pair,alt,pair,alt)
    r=(start,*(choices[i][bits[i]] for i in range(4)),end)
    return Cell(p,d,r,(0,)+tuple(slot for slot,bit in zip((1,3,5),bits[4:]) if bit),bass)
BOOK=tuple(tuple(cell(p,d) for d in range(16)) for p in range(4))
LOOKUP=tuple({c.onsets():c.digit for c in row} for row in BOOK)

def cells(d):return [BOOK[i%4][int(v,16)] for i,v in enumerate(d)]

def events(cs,jitter=0,bpm=BPM,seed=7):
    rng=random.Random(seed);step=30000/bpm
    return sorted([{'t_ms':(SLOTS*i+slot)*step+rng.uniform(-jitter,jitter),'note':p,'velocity':72} for i,c in enumerate(cs) for slot,p in c.onsets()],key=lambda x:x['t_ms'])

def decode(ev,n,bpm=BPM,origin=0,window=45):
    step=30000/bpm; bins=[[] for _ in range(n)]
    if not 0<window<step/2:raise ValueError('clock window')
    for e in ev:
        if not 1<=e['velocity']<=127:raise ValueError('note-on required')
        q=(e['t_ms']-origin)/step;k=round(q)
        if not 0<=k<n*SLOTS or abs(q-k)*step>window:raise ValueError('off grid')
        bins[k//SLOTS].append((k%SLOTS,e['note']))
    out=[]
    for p,b in enumerate(bins):
        k=tuple(sorted(b))
        if k not in LOOKUP[p%4]:raise ValueError(f'invalid Hamming cell {p}')
        out.append(HEX[LOOKUP[p%4][k]])
    return ''.join(out)

def midi(cs,path,bpm=BPM):
    ev=[(0,0,b'\xff\x51\x03'+int(60_000_000/bpm).to_bytes(3,'big')),(0,0,b'\xff\x58\x04\x03\x02\x18\x08'),(0,0,b'\xc0\x00')]
    def note(p,t,d,v):ev.extend([(t,2,bytes([144,p,v])),(t+d,1,bytes([128,p,0]))])
    for i,c in enumerate(cs):
        base=i*SLOTS*240
        for j,p in enumerate(c.right):note(p,base+j*240,204,75 if j in (0,2,4) else 67)
        for a,b in zip(c.left_attacks,(*c.left_attacks[1:],SLOTS)):note(c.bass,base+a*240,(b-a)*240-15,60)
    tr=bytearray();prev=0
    for t,_,b in sorted(ev):tr+=vlq(t-prev)+b;prev=t
    tr+=vlq(len(cs)*SLOTS*240-prev)+b'\xff\x2f\x00'
    Path(path).write_bytes(b'MThd'+struct.pack('>IHHH',6,0,1,480)+b'MTrk'+struct.pack('>I',len(tr))+tr)

def verify():
    distance=min(sum(a!=b for a,b in zip(hamming(i),hamming(j))) for i,j in itertools.combinations(range(16),2))
    assert distance==3
    nd=ni=ns=nt=edges=internal=0
    for p,row in enumerate(BOOK):
        assert len(LOOKUP[p])==16
        for c in row:
            assert set(x%12 for x in (*c.right,c.bass))<=CHORD_PCS[p]
            assert 21<=c.bass<min(c.right)<=max(c.right)<=108
            assert max(c.right)-min(c.right)<=9 and all(x in PHASES[p][5] for x in c.right)
            for a,b in zip(c.right,c.right[1:]):check_step((c.bass,a),(c.bass,b));internal+=1
            for q in BOOK[(p+1)%4]:check_step((c.bass,c.right[-1]),(q.bass,q.right[0]));edges+=1
            ev=list(c.onsets()); assert tuple(ev) in LOOKUP[p]
            for i,(slot,pitch) in enumerate(ev):
                rem=ev[:i]+ev[i+1:];assert tuple(sorted(rem)) not in LOOKUP[p];nd+=1
                for pp in range(21,109):
                    if pp==pitch:continue
                    assert tuple(sorted(rem+[(slot,pp)])) not in LOOKUP[p];ns+=1
                for ss in range(SLOTS):
                    if ss==slot:continue
                    assert tuple(sorted(rem+[(ss,pitch)])) not in LOOKUP[p];nt+=1
            for slot in range(SLOTS):
                for pitch in range(21,109):assert tuple(sorted(ev+[(slot,pitch)])) not in LOOKUP[p];ni+=1
    return {'cells':64,'unique_per_phase':16,'internal_steps':internal,'adjacent_cell_pairs':edges,'hamming_distance':distance,'beats_per_cell':3,'bits_per_cell':4,'rejected_single_note_deletions':nd,'rejected_single_note_insertions':ni,'rejected_same_slot_pitch_substitutions':ns,'rejected_single_note_slot_shifts':nt,'undetected_single_note_slot_shifts':0,'qualification':'known phase and clock, one grid edit; two edits/valid wrong code/real human performance not certified'}

if __name__=='__main__':
    co=Codec(dictionary(frequencies(ROOT/'fixtures/frequency_sample.tsv')));out=ROOT/'artifacts';out.mkdir(exist_ok=True)
    r=verify();rng=random.Random(17)
    texts=['','я не знаю.','Я пишу музыку.','Привет, мир! 2026 ₽\nЁж 🎹','e\u0301 é\r\n']+[''.join(chr(rng.choice([rng.randrange(32,127),rng.randrange(0x400,0x500),rng.randrange(0x1F300,0x1FA00)])) for _ in range(rng.randrange(1,40))) for _ in range(252)]
    for t in texts:
        d=co.encode(t);assert co.decode(decode(events(cells(d),30),len(d)))==t
    r['jitter_roundtrip_cases']=len(texts);r['jitter_ms']=30
    text='я не знаю.';d=co.encode(text);cs=cells(d)
    (out/'robust_codebook.json').write_text(json.dumps([[{'phase':c.phase,'digit':HEX[c.digit],'rh':c.right,'lh_bass':c.bass,'lh_attacks':c.left_attacks,'rh_fingers':[PHASES[c.phase][5][x] for x in c.right],'lh_finger':LF[c.bass],'hamming_bits':hamming(c.digit)} for c in row] for row in BOOK],indent=2)+'\n')
    (out/'robust_demo.json').write_text(json.dumps({'text':text,'digits':d,'bpm':BPM,'cells':len(cs),'duration_s':len(cs)*180/BPM,'onsets':events(cs)},ensure_ascii=False,indent=2)+'\n')
    midi(cs,out/'robust_demo.mid');(out/'robust_verification.json').write_text(json.dumps(r,indent=2)+'\n');print(json.dumps(r,indent=2))
