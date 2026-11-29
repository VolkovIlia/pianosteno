#!/usr/bin/env python3
"""Three independently certified *illustrative* pedagogical templates.
These are separate training phrases, not yet integrated into live reference codec.
Only the explicitly encoded symbolic predicates are certified.
"""
from pathlib import Path
import json, struct, itertools
from pianosteno import vlq, ROOT

CHORDS=({0,4,7},{0,5,9},{7,11,2},{0,4,7})
BASS=(48,53,55,48)
CHORD_VOICES=((48,60,64,67),(53,60,65,69),(55,59,62,67),(48,60,64,67))
CHORD_FINGERS=((5,1,3,5),(2,1,3,5),(1,1,2,5),(5,1,3,5))
ARP=((64,60,64,67),(65,69,72,69),(62,67,62,59),(60,64,67,60))
ARP_F=((3,1,3,5),(1,3,5,3),(2,5,2,1),(1,3,5,1))
SCALE=((60,62,64,65,67,69,67,67),(65,67,69,71,72,71,69,65),(62,64,62,67,62,64,62,59),(60,62,64,65,67,65,64,60))
SCALE_F=((1,2,3,1,2,3,2,2),(1,2,3,4,5,4,3,1),(2,3,2,5,2,3,2,1),(1,2,3,4,5,4,3,1))

def sign(x):return (x>0)-(x<0)
def check_voiceleading(x,y):
    for i,j in itertools.combinations(range(len(x)),2):
        if (x[j]-x[i])%12==(y[j]-y[i])%12 and (x[j]-x[i])%12 in (0,7):
            assert (y[i]-x[i])*(y[j]-x[j])<=0, ('parallel',x,y,i,j)
    # Strict hidden perfect intervals in outer voices for these examples.
    if (y[-1]-y[0])%12 in (0,7):assert (y[0]-x[0])*(y[-1]-x[-1])<=0
    for p,q in zip(x,y):
        if p%12==11:assert q==p+1

def validate():
    for i,v in enumerate(CHORD_VOICES):
        assert set(p%12 for p in v)==CHORDS[i]
        assert all(a<b for a,b in zip(v,v[1:]))
        assert all(b-a<=12 for a,b in zip(v[1:],v[2:]))
        assert v[-1]-v[1]<=9
        assert len(set(CHORD_FINGERS[i][1:]))==3
        assert list(CHORD_FINGERS[i][1:])==sorted(CHORD_FINGERS[i][1:])
        if i:check_voiceleading(CHORD_VOICES[i-1],v)
    nonchord=0
    for name,seqs,fs in [('arpeggio',ARP,ARP_F),('scale_passage',SCALE,SCALE_F)]:
        full=[(i,p) for i,ps in enumerate(seqs) for p in ps]
        for k,(i,p) in enumerate(full):
            j=k%len(seqs[i]);assert 48<=BASS[i]<p<=84 and 1<=fs[i][j]<=5
            if p%12 not in CHORDS[i]:
                assert name=='scale_passage' and j%2==1 and 0<k<len(full)-1
                left,right=full[k-1][1],full[k+1][1]
                a,b=p-left,right-p
                assert 0<abs(a)<=2 and 0<abs(b)<=2 and (sign(a)==sign(b) or left==right)
                nonchord+=1
            if k:
                q,prev=full[k-1]
                assert abs(p-prev)<=9
                if q!=i:check_voiceleading((BASS[q],prev),(BASS[i],p))
        # D leading tone at end of third bar resolves to C in the last bar.
        assert seqs[2][-1]%12==11 and seqs[3][0]==seqs[2][-1]+1
    return {'templates':3,'four_voice_transitions':3,'two_voice_harmonic_boundaries':6,'weak_beat_passing_or_neighbor_tones':nonchord,'qualification':'symbolic examples; phrase types not yet part of universal reference codec; fingering suggestions unvalidated by a pianist'}

def records():
    # All pitches in MIDI notes. Unit eighth-note. Bass and upper parts independently annotated.
    out={}
    for name,seq,fs,slots,word in [('chords',CHORD_VOICES,CHORD_FINGERS,4,'это'),('arpeggio',ARP,ARP_F,4,'что'),('scale_passage',SCALE,SCALE_F,8,'я')]:
        notes=[]
        for i,ps in enumerate(seq):
            base=i*slots
            if name=='chords':
                notes.extend({'slot':base,'duration':slots,'pitch':p,'hand':'L' if k==0 else 'R','finger':fs[i][k],'harmony':['I','IV','V','I'][i],'role':'chord'} for k,p in enumerate(ps))
            else:
                notes.append({'slot':base,'duration':slots,'pitch':BASS[i],'hand':'L','finger':[5,2,1,5][i],'harmony':['I','IV','V','I'][i],'role':'chord'})
                for j,p in enumerate(ps):notes.append({'slot':base+j,'duration':1,'pitch':p,'hand':'R','finger':fs[i][j],'harmony':['I','IV','V','I'][i],'role':'chord' if p%12 in CHORDS[i] else 'passing_or_neighbor'})
        out[name]={'meter':'2/4' if slots==4 else '4/4','slots':4*slots,'example_outline_literal':word,'notes':notes,'integrated_in_reference_codec':False}
    return out

def midi(record,path,bpm=72):
    ev=[(0,0,b'\xff\x51\x03'+int(60_000_000/bpm).to_bytes(3,'big')),(0,0,bytes([255,88,4,int(record['meter'][0]),2,24,8])),(0,0,b'\xc0\x00')]
    for n in record['notes']:
        t=n['slot']*240;p=n['pitch'];d=n['duration']*240-24
        ev.extend([(t,2,bytes([144,p,72 if n['hand']=='R' else 60])),(t+d,1,bytes([128,p,0]))])
    tr=bytearray();prev=0
    for t,_,b in sorted(ev):tr+=vlq(t-prev)+b;prev=t
    tr+=vlq(record['slots']*240-prev)+b'\xff\x2f\x00'
    path.write_bytes(b'MThd'+struct.pack('>IHHH',6,0,1,480)+b'MTrk'+struct.pack('>I',len(tr))+tr)

if __name__=='__main__':
    result=validate();r=records();path=ROOT/'artifacts';path.mkdir(exist_ok=True)
    (path/'academic_templates.json').write_text(json.dumps(r,ensure_ascii=False,indent=2)+'\n')
    (path/'academic_verification.json').write_text(json.dumps(result,indent=2)+'\n')
    for key,item in r.items():midi(item,path/f'template_{key}.mid')
    print(json.dumps(result,indent=2))
