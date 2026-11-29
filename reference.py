"""Executable constructive baseline; not a trained stenographic dictionary."""
import random, itertools, json
from pathlib import Path
COMMON=['я ', 'и ', 'в ', 'не ', 'на ', 'это ']
EXT=list('абвгдеёжзийклмнопрстуфхцчшщъыьэюя')+list('0123456789')+[' ','.',',','!','?',':',';','—','-','…','«','»','(',')','\n','\t','/','@','#','%',None]
assert len(EXT)==64
END=63
TERMINAL={'.','!','?','…','\n'}
# 2/4 cell, four eighths; bass held. No synthesized accompaniment.
H=[(48,(60,64,67)),(41,(60,65,69)),(43,(59,62,67))]
# I -> IV -> V -> I; all cells start/end at lowest tone.
def cell(phase,d):
    bass,tones=H[phase]; a,b=divmod(d,3)
    return (bass,tones[0],tones[a],tones[b],tones[0])
def digits3(n): return [n//64,n//8%8,n%8]
def encode(text):
    out=[]; phase=0
    def put(d):
        nonlocal phase
        out.append(cell(phase,d)); phase=(phase+1)%3
    def finish():
        # strictly subsequent I, reached via V (including across code boundaries)
        while True:
            old=phase; put(8)
            if old==0: break
    i=0
    while i<len(text):
        w=next((w for w in COMMON if text.startswith(w,i)),None)
        if w is not None: put(COMMON.index(w)); i+=len(w); continue
        c=text[i]; i+=1
        if c in EXT:
            n=EXT.index(c); put(6); put(n//8); put(n%8)
            if c in TERMINAL: finish()
        else:
            for b in c.encode('utf-8'):
                put(7)
                for d in digits3(b): put(d)
    put(6); put(END//8); put(END%8); finish()
    return out

def decode(cells):
    phase=0; pos=0; out=bytearray()
    def get():
        nonlocal phase,pos
        if pos>=len(cells): raise ValueError('truncated')
        table={cell(phase,d):d for d in range(9)}
        if tuple(cells[pos]) not in table: raise ValueError('invalid cell')
        d=table[tuple(cells[pos])]; pos+=1; phase=(phase+1)%3; return d
    def data():
        d=get()
        if d==8: raise ValueError('unexpected cadence')
        return d
    def finish():
        while True:
            old=phase
            if get()!=8: raise ValueError('missing cadence')
            if old==0: break
    while True:
        d=data()
        if d<6: out.extend(COMMON[d].encode())
        elif d==6:
            n=data()*8+data()
            if n==END:
                finish()
                if pos!=len(cells): raise ValueError('trailing data')
                return out.decode('utf-8','strict')
            c=EXT[n]; out.extend(c.encode())
            if c in TERMINAL: finish()
        else:
            n=data()*64+data()*8+data()
            if n>255: raise ValueError('invalid byte')
            out.append(n)

def write_midi(cells,path):
    import struct
    def vlq(n):
        a=[n&127]; n>>=7
        while n: a.insert(0,(n&127)|128); n>>=7
        return bytes(a)
    track=bytearray(b'\x00\xff\x51\x03\x0b\x71\xb0\x00\xff\x58\x04\x02\x02\x18\x08') # 80 bpm, 2/4
    def ev(dt,*b): track.extend(vlq(dt)+bytes(b))
    for bass,*notes in cells:
        ev(0,0x90,bass,65)
        for n in notes:
            ev(0,0x90,n,75); ev(240,0x80,n,0)
        ev(0,0x80,bass,0)
    ev(0,0xff,0x2f,0)
    Path(path).write_bytes(b'MThd'+struct.pack('>IHHH',6,0,1,480)+b'MTrk'+struct.pack('>I',len(track))+track)

def tests():
    transitions=0
    for p,d,e in itertools.product(range(3),range(9),range(9)):
        a=cell(p,d); b=cell((p+1)%3,e)
        assert len({cell(p,i) for i in range(9)})==9
        assert all(n in H[p][1] for n in a[1:])
        assert max(a[1:])-min(a[1:])<=9
        assert abs(a[-1]-b[1])<=1
        transitions+=1
    codes=[(i,) for i in range(6)]+[(6,i,j) for i in range(8) for j in range(8)]+[(7,*digits3(i)) for i in range(256)]
    assert len(set(codes))==len(codes)
    assert all(not (len(a)<len(b) and b[:len(a)]==a) for a in codes for b in codes)
    rng=random.Random(42)
    samples=['','Я пишу музыку.','её ЕЁ 123, 45 ₽!\n«тест» — (да?)','a\x00\r\n😀','е\u0308','я и в не на это ']+[chr(i) for i in range(256)]
    pool='абвгдеёжзийклмнопрстуфхцчшщъыьэюя ABC123.,!?—\n😀€\u0301'
    samples += [''.join(rng.choices(pool,k=rng.randrange(80))) for _ in range(2000)]
    for s in samples: assert decode(encode(s))==s
    for s in samples[:6]:
        c=encode(s)
        for i in range(len(c)):
            try: decode(c[:i])
            except ValueError: pass
            else: raise AssertionError('truncation accepted')
    return {'adjacent_cell_pairs':transitions,'unique_prefix_codes':len(codes),'roundtrip_cases':len(samples),'seed':42,'sample_cells':len(encode('Я пишу музыку.')),'limitations':'symbolic cells only; no timing recognition, corpus fitting, fingering or human validation'}
if __name__=='__main__':
    r=tests(); print(json.dumps(r,ensure_ascii=False,indent=2)); write_midi(encode('Я пишу музыку.'),Path(__file__).with_name('demo.mid'))
